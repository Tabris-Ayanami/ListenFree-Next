//! Shared Windows Explorer-style multi-selection engine for track lists and grids.
//!
//! Supports:
//! - Plain click: select single item, update `anchor` and `focus`.
//! - `Ctrl+Click` (`Cmd+Click` on macOS): toggle membership, update `anchor` and `focus`.
//! - `Shift+Click`: select contiguous range `[anchor..=target]` in `ordered`, replacing prior
//!   selection, preserving `anchor`, updating `focus`.
//! - `Ctrl+Shift+Click`: add contiguous range `[anchor..=target]` into existing selection without
//!   clearing earlier selections, preserving `anchor`, updating `focus`.
//! - Right-click: preserve multi-selection if target is already selected; otherwise replace
//!   selection with `{target}`.
//! - `Ctrl+A` (`select_all`), `Esc` (`clear`), `retain_visible`, and keyboard `navigate`
//!   (with optional `Shift` extension).

use std::hash::Hash;

use rustc_hash::FxHashSet;

/// Returns `true` when the platform's primary multi-select modifier is held
/// (`Ctrl` on Windows/Linux, `Cmd` or `Ctrl` on macOS).
#[inline]
pub const fn is_primary_modifier(control: bool, platform: bool) -> bool {
    control || (cfg!(target_os = "macos") && platform)
}

/// Double-click playback guard: rapid `Ctrl+Click` toggles or `Shift+Click` range selections
/// must never accidentally trigger playback.
#[inline]
pub const fn should_activate_double_click(click_count: usize, ctrl: bool, shift: bool) -> bool {
    click_count >= 2 && !ctrl && !shift
}

#[derive(Clone, Debug)]
pub struct TrackSelectionState<K: Eq + Hash + Clone> {
    selected: FxHashSet<K>,
    anchor: Option<K>,
    focus: Option<K>,
}

impl<K: Eq + Hash + Clone> Default for TrackSelectionState<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Eq + Hash + Clone> TrackSelectionState<K> {
    pub fn new() -> Self {
        Self {
            selected: FxHashSet::default(),
            anchor: None,
            focus: None,
        }
    }

    /// Replaces selection with `{key}`, setting both `anchor` and `focus` to `key`.
    /// Returns `true` if the selection state changed.
    pub fn select_single(&mut self, key: K) -> bool {
        let already_exact = self.selected.len() == 1
            && self.selected.contains(&key)
            && self.anchor.as_ref() == Some(&key)
            && self.focus.as_ref() == Some(&key);
        if already_exact {
            return false;
        }
        self.selected.clear();
        self.selected.insert(key.clone());
        self.anchor = Some(key.clone());
        self.focus = Some(key);
        true
    }

    /// Windows Explorer click semantics.
    /// Returns `true` when `selected`, `anchor`, or `focus` changed.
    pub fn click(&mut self, key: K, ctrl: bool, shift: bool, ordered: &[K]) -> bool {
        match (ctrl, shift) {
            (false, false) => self.select_single(key),
            (true, false) => {
                if self.selected.contains(&key) {
                    self.selected.remove(&key);
                } else {
                    self.selected.insert(key.clone());
                }
                self.anchor = Some(key.clone());
                self.focus = Some(key);
                true
            }
            (false, true) => {
                let target_idx = ordered.iter().position(|k| k == &key);
                let anchor_idx = self
                    .anchor
                    .as_ref()
                    .and_then(|a| ordered.iter().position(|k| k == a));

                if let (Some(a_idx), Some(t_idx)) = (anchor_idx, target_idx) {
                    let lo = a_idx.min(t_idx);
                    let hi = a_idx.max(t_idx);
                    let next_selected: FxHashSet<K> = ordered[lo..=hi].iter().cloned().collect();
                    let changed =
                        self.selected != next_selected || self.focus.as_ref() != Some(&key);
                    self.selected = next_selected;
                    self.focus = Some(key);
                    changed
                } else {
                    self.select_single(key)
                }
            }
            (true, true) => {
                let target_idx = ordered.iter().position(|k| k == &key);
                let anchor_idx = self
                    .anchor
                    .as_ref()
                    .and_then(|a| ordered.iter().position(|k| k == a));

                if let (Some(a_idx), Some(t_idx)) = (anchor_idx, target_idx) {
                    let lo = a_idx.min(t_idx);
                    let hi = a_idx.max(t_idx);
                    let mut changed = false;
                    for item in &ordered[lo..=hi] {
                        if self.selected.insert(item.clone()) {
                            changed = true;
                        }
                    }
                    if self.focus.as_ref() != Some(&key) {
                        self.focus = Some(key);
                        changed = true;
                    }
                    changed
                } else {
                    let mut changed = self.selected.insert(key.clone());
                    if self.anchor.as_ref() != Some(&key) {
                        self.anchor = Some(key.clone());
                        changed = true;
                    }
                    if self.focus.as_ref() != Some(&key) {
                        self.focus = Some(key);
                        changed = true;
                    }
                    changed
                }
            }
        }
    }

    /// Windows Explorer right-click semantics:
    /// - If `key` is already in the selection, preserves multi-selection and returns `false`.
    /// - Otherwise replaces selection with `{key}`, updates `anchor` and `focus`, and returns `true`.
    pub fn right_click(&mut self, key: K) -> bool {
        if self.selected.contains(&key) {
            return false;
        }
        self.selected.clear();
        self.selected.insert(key.clone());
        self.anchor = Some(key.clone());
        self.focus = Some(key);
        true
    }

    /// Selects every item in `ordered` (`Ctrl+A`).
    /// Returns `true` if the selection changed.
    pub fn select_all(&mut self, ordered: &[K]) -> bool {
        if ordered.is_empty() {
            return self.clear();
        }
        let next_selected: FxHashSet<K> = ordered.iter().cloned().collect();
        if self.selected == next_selected {
            return false;
        }
        self.selected = next_selected;
        if self
            .anchor
            .as_ref()
            .is_none_or(|a| !self.selected.contains(a))
        {
            self.anchor = ordered.first().cloned();
        }
        if self
            .focus
            .as_ref()
            .is_none_or(|f| !self.selected.contains(f))
        {
            self.focus = ordered.last().cloned();
        }
        true
    }

    /// Clears the selection (`Esc`).
    /// Returns `false` if already empty so `Esc` can bubble to page back navigation.
    pub fn clear(&mut self) -> bool {
        if self.selected.is_empty() {
            self.anchor = None;
            self.focus = None;
            return false;
        }
        self.selected.clear();
        self.anchor = None;
        self.focus = None;
        true
    }

    /// Prunes keys no longer present in `ordered` (e.g., after filtering or deletion).
    /// Returns `true` if any selected key, anchor, or focus was pruned.
    pub fn retain_visible(&mut self, ordered: &[K]) -> bool {
        let visible: FxHashSet<&K> = ordered.iter().collect();
        let prev_len = self.selected.len();
        self.selected.retain(|k| visible.contains(k));
        let mut changed = self.selected.len() != prev_len;
        if self.anchor.as_ref().is_some_and(|a| !visible.contains(a)) {
            self.anchor = None;
            changed = true;
        }
        if self.focus.as_ref().is_some_and(|f| !visible.contains(f)) {
            self.focus = None;
            changed = true;
        }
        changed
    }

    /// Keyboard navigation (`Arrow` / `Home` / `End` / `PageUp` / `PageDown`, with optional `Shift`).
    /// Returns `true` if selection state changed.
    pub fn navigate(&mut self, next_idx: usize, extend_shift: bool, ordered: &[K]) -> bool {
        let Some(target) = ordered.get(next_idx).cloned() else {
            return false;
        };

        if !extend_shift {
            return self.select_single(target);
        }

        let anchor_idx = self
            .anchor
            .as_ref()
            .and_then(|a| ordered.iter().position(|k| k == a))
            .or_else(|| {
                let idx = self
                    .focus
                    .as_ref()
                    .and_then(|f| ordered.iter().position(|k| k == f))
                    .unwrap_or(next_idx);
                self.anchor = ordered.get(idx).cloned();
                Some(idx)
            })
            .unwrap_or(next_idx);

        let lo = anchor_idx.min(next_idx);
        let hi = anchor_idx.max(next_idx);
        let next_selected: FxHashSet<K> = ordered[lo..=hi].iter().cloned().collect();
        let changed = self.selected != next_selected || self.focus.as_ref() != Some(&target);
        self.selected = next_selected;
        self.focus = Some(target);
        changed
    }

    #[inline]
    pub fn contains(&self, key: &K) -> bool {
        self.selected.contains(key)
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.selected.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    #[inline]
    pub fn is_multi(&self) -> bool {
        self.selected.len() > 1
    }

    /// Returns the sole selected key when `len() == 1`, otherwise `None`.
    pub fn single(&self) -> Option<&K> {
        if self.selected.len() == 1 {
            self.selected.iter().next()
        } else {
            None
        }
    }

    #[inline]
    pub fn anchor(&self) -> Option<&K> {
        self.anchor.as_ref()
    }

    #[inline]
    pub fn focus(&self) -> Option<&K> {
        self.focus.as_ref()
    }

    /// Resolves the active cursor row index in `ordered` for keyboard navigation / `Enter`.
    pub fn focus_index(&self, ordered: &[K]) -> Option<usize> {
        if let Some(focus) = self.focus.as_ref()
            && let Some(idx) = ordered.iter().position(|k| k == focus)
        {
            return Some(idx);
        }
        if let Some(single) = self.single()
            && let Some(idx) = ordered.iter().position(|k| k == single)
        {
            return Some(idx);
        }
        ordered.iter().position(|k| self.selected.contains(k))
    }

    /// Returns all currently selected keys in their visual order within `ordered`.
    pub fn selected_in_order<'a>(&self, ordered: &'a [K]) -> Vec<&'a K> {
        ordered
            .iter()
            .filter(|k| self.selected.contains(*k))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{TrackSelectionState, should_activate_double_click};

    #[test]
    fn plain_click_replaces_selection_and_is_idempotent() {
        let ordered = [10, 20, 30, 40];
        let mut sel = TrackSelectionState::new();
        assert!(sel.is_empty());
        assert_eq!(sel.len(), 0);
        assert_eq!(sel.single(), None);

        assert!(sel.click(20, false, false, &ordered));
        assert_eq!(sel.len(), 1);
        assert!(sel.contains(&20));
        assert_eq!(sel.single(), Some(&20));
        assert_eq!(sel.anchor(), Some(&20));
        assert_eq!(sel.focus(), Some(&20));

        // Clicking the same sole item again is a no-op.
        assert!(!sel.click(20, false, false, &ordered));

        // Clicking a different item replaces the selection.
        assert!(sel.click(40, false, false, &ordered));
        assert!(!sel.contains(&20));
        assert!(sel.contains(&40));
        assert_eq!(sel.single(), Some(&40));
    }

    #[test]
    fn ctrl_click_toggles_items_and_updates_anchor_and_focus() {
        let ordered = [1, 2, 3, 4, 5];
        let mut sel = TrackSelectionState::new();

        assert!(sel.click(2, false, false, &ordered));
        assert!(sel.click(4, true, false, &ordered));
        assert_eq!(sel.selected_in_order(&ordered), vec![&2, &4]);
        assert_eq!(sel.single(), None);
        assert_eq!(sel.anchor(), Some(&4));
        assert_eq!(sel.focus(), Some(&4));

        // Toggle 2 off via Ctrl+Click.
        assert!(sel.click(2, true, false, &ordered));
        assert_eq!(sel.selected_in_order(&ordered), vec![&4]);
        assert_eq!(sel.single(), Some(&4));
        assert_eq!(sel.anchor(), Some(&2));
        assert_eq!(sel.focus(), Some(&2));

        // Toggle last item off leaves selection empty, so Esc (clear) returns false.
        assert!(sel.click(4, true, false, &ordered));
        assert!(sel.is_empty());
        assert!(!sel.clear());
    }

    #[test]
    fn shift_click_selects_contiguous_range_preserving_anchor() {
        let ordered = ["a", "b", "c", "d", "e"];
        let mut sel = TrackSelectionState::new();

        sel.click("c", false, false, &ordered);
        // Downward range c..=e
        assert!(sel.click("e", false, true, &ordered));
        assert_eq!(sel.selected_in_order(&ordered), vec![&"c", &"d", &"e"]);
        assert_eq!(sel.anchor(), Some(&"c"));
        assert_eq!(sel.focus(), Some(&"e"));

        // Pivot upward around original anchor c -> a..=c (replaces d, e)
        assert!(sel.click("a", false, true, &ordered));
        assert_eq!(sel.selected_in_order(&ordered), vec![&"a", &"b", &"c"]);
        assert_eq!(sel.anchor(), Some(&"c"));
        assert_eq!(sel.focus(), Some(&"a"));
    }

    #[test]
    fn ctrl_shift_click_adds_range_without_clearing_prior_selection() {
        let ordered = [1, 2, 3, 4, 5, 6, 7];
        let mut sel = TrackSelectionState::new();

        // Select 1..=2
        sel.click(1, false, false, &ordered);
        sel.click(2, false, true, &ordered);
        assert_eq!(sel.selected_in_order(&ordered), vec![&1, &2]);

        // Ctrl+Click 5 to start a second disjoint anchor
        sel.click(5, true, false, &ordered);
        assert_eq!(sel.selected_in_order(&ordered), vec![&1, &2, &5]);
        assert_eq!(sel.anchor(), Some(&5));

        // Ctrl+Shift+Click 7 adds 5..=7 while keeping 1 and 2!
        assert!(sel.click(7, true, true, &ordered));
        assert_eq!(sel.selected_in_order(&ordered), vec![&1, &2, &5, &6, &7]);
        assert_eq!(sel.anchor(), Some(&5));
        assert_eq!(sel.focus(), Some(&7));
    }

    #[test]
    fn right_click_preserves_multi_selection_or_replaces_when_unselected() {
        let ordered = [1, 2, 3, 4];
        let mut sel = TrackSelectionState::new();

        sel.click(1, false, false, &ordered);
        sel.click(3, true, false, &ordered);
        assert_eq!(sel.selected_in_order(&ordered), vec![&1, &3]);

        // Right-clicking an already selected row preserves {1, 3} and returns false.
        assert!(!sel.right_click(3));
        assert_eq!(sel.selected_in_order(&ordered), vec![&1, &3]);

        // Right-clicking an unselected row replaces selection with {2} and returns true.
        assert!(sel.right_click(2));
        assert_eq!(sel.selected_in_order(&ordered), vec![&2]);
        assert_eq!(sel.anchor(), Some(&2));
        assert_eq!(sel.focus(), Some(&2));
    }

    #[test]
    fn select_all_clear_and_retain_visible() {
        let ordered = [10, 20, 30, 40];
        let mut sel = TrackSelectionState::new();

        assert!(sel.select_all(&ordered));
        assert_eq!(sel.len(), 4);
        assert_eq!(sel.selected_in_order(&ordered), vec![&10, &20, &30, &40]);
        // Second Ctrl+A is idempotent.
        assert!(!sel.select_all(&ordered));

        // Filtering down to [20, 40] prunes 10 and 30.
        assert!(sel.retain_visible(&[20, 40]));
        assert_eq!(sel.selected_in_order(&ordered), vec![&20, &40]);
        assert!(!sel.retain_visible(&[20, 40]));

        // Esc clears selection once, then returns false so page back navigation can run.
        assert!(sel.clear());
        assert!(sel.is_empty());
        assert!(!sel.clear());
    }

    #[test]
    fn keyboard_navigate_and_shift_extend() {
        let ordered = [100, 200, 300, 400, 500];
        let mut sel = TrackSelectionState::new();

        assert!(sel.navigate(1, false, &ordered));
        assert_eq!(sel.selected_in_order(&ordered), vec![&200]);
        assert_eq!(sel.focus_index(&ordered), Some(1));

        // Shift+Down extends to 1..=3
        assert!(sel.navigate(2, true, &ordered));
        assert!(sel.navigate(3, true, &ordered));
        assert_eq!(sel.selected_in_order(&ordered), vec![&200, &300, &400]);
        assert_eq!(sel.anchor(), Some(&200));
        assert_eq!(sel.focus_index(&ordered), Some(3));

        // Shift+Up shrinks back to 1..=2
        assert!(sel.navigate(2, true, &ordered));
        assert_eq!(sel.selected_in_order(&ordered), vec![&200, &300]);

        // Plain arrow collapses to single target
        assert!(sel.navigate(4, false, &ordered));
        assert_eq!(sel.selected_in_order(&ordered), vec![&500]);
        assert_eq!(sel.anchor(), Some(&500));
    }

    #[test]
    fn double_click_guard_blocks_ctrl_and_shift_modifiers() {
        assert!(!should_activate_double_click(1, false, false));
        assert!(should_activate_double_click(2, false, false));
        assert!(!should_activate_double_click(2, true, false));
        assert!(!should_activate_double_click(2, false, true));
        assert!(!should_activate_double_click(3, true, true));
    }
}
