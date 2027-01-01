// SPDX-License-Identifier: GPL-2.0-or-later
//! Only the Maps view is folded. Every row in `visible` still indexes the
//! chosen BSP, so the board, players, thumbnails and Play agree by construction.
use super::{Browser, Map, catalogue::Edition};

impl Browser {
    fn matches_filters(&self, m: &Map) -> bool {
        m.mode == Some(self.mode)
            && (!self.installed || m.installed)
            && (self.tier == 0 || self.tier % 11 == m.tier as usize)
            && (self.classes == 0 || m.has_timer() == (self.classes == 1))
    }
    fn build_index(&self, id: &str) -> Option<usize> {
        self.maps
            .binary_search_by(|map| map.id.as_str().cmp(id))
            .ok()
    }
    // Emit one row at the family head. An exact search overrides a saved
    // choice temporarily, even if another slug contains the entire query.
    pub(super) fn listed_build(&self, i: usize) -> Option<usize> {
        let m = &self.maps[i];
        let matches = |m: &Map| self.matches_filters(m) && m.id.contains(&self.query);
        let Some(edition) = &m.edition else {
            return matches(m).then_some(i);
        };
        if edition.index != 0 || m.mode != Some(self.mode) {
            return None;
        }
        let pick = self.picks.get(&m.id);
        edition
            .ids
            .iter()
            .filter_map(|id| self.build_index(id))
            .filter(|&i| matches(&self.maps[i]))
            .min_by_key(|&i| {
                let m = &self.maps[i];
                // Prefer a downloadable edition to an unavailable family head,
                // but never override an exact query, a saved pick or local play.
                #[cfg(feature = "menu-web")]
                let unavailable = self.web && !m.installed && m.offer.is_none();
                #[cfg(not(feature = "menu-web"))]
                let unavailable = false;
                (
                    m.id != self.query,
                    pick != Some(&m.id),
                    !m.installed,
                    unavailable,
                )
            })
    }
    pub fn build_switch(&self) -> Option<&Edition> {
        self.selected()?.edition.as_ref().filter(|_| self.page == 1)
    }
    pub(super) fn choose_build(&mut self, next: bool) {
        let Some(e) = self.build_switch() else { return };
        let n = e.ids.len();
        let Some(other) = (1..n)
            .map(|step| (e.index + if next { step } else { n - step }) % n)
            .filter_map(|i| self.build_index(&e.ids[i]))
            .find(|&i| self.matches_filters(&self.maps[i]))
        else {
            self.note = "Other builds are hidden by your filters".into();
            return;
        };
        let id = &self.maps[other].id;
        let clear = !id.contains(&self.query) || e.ids[e.index] == self.query;
        self.picks.insert(e.ids[0].clone(), id.clone());
        if clear {
            // A different build need not share any characters with an alias.
            self.query.clear();
        }
        // A different edition can belong to a different tier. Restore the
        // family at its new position rather than replacing a row in place.
        self.refilter();
    }
}
