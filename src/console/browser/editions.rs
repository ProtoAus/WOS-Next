// SPDX-License-Identifier: GPL-2.0-or-later
//! Only the Maps view is folded. Every row in `visible` still indexes the
//! chosen BSP, so the board, players, thumbnails and Play agree by construction.
use super::{Browser, Map, catalogue::Edition};

impl Browser {
    fn matches_filters(&self, m: &Map) -> bool {
        (!self.installed || m.installed)
            && (self.tier == 0 || self.tier % 11 == m.tier as usize)
            && (self.classes == 0 || crate::maps::compat::course(&m.id) == (self.classes == 1))
    }
    fn other_build(&self, m: &Map) -> Option<usize> {
        let id = match m.edition.as_ref()? {
            Edition::Momentum(id) | Edition::Css(id) => id,
        };
        self.maps.binary_search_by(|map| map.id.cmp(id)).ok()
    }
    // Order by canonical name, but search both names. A search for just the
    // port name should surface that build, not its sibling.
    pub(super) fn listed_build(&self, i: usize) -> Option<usize> {
        let m = &self.maps[i];
        if m.is_css() {
            return None;
        }
        let matches = |m: &Map| self.matches_filters(m) && m.id.contains(&self.query);
        let mom = matches(m);
        if let Some(other) = self.other_build(m) {
            let css = &self.maps[other];
            if matches(css)
                && (!mom
                    || self
                        .picks
                        .get(&m.id)
                        .copied()
                        .unwrap_or(!m.installed && css.installed))
            {
                return Some(other);
            }
        }
        mom.then_some(i)
    }
    pub fn build_switch(&self) -> Option<bool> {
        let m = self.selected()?;
        (self.page == 1 && m.edition.is_some()).then(|| m.is_css())
    }
    pub(super) fn choose_build(&mut self, css: bool) {
        let Some(current) = self.build_switch() else {
            return;
        };
        if css == current {
            return;
        }
        let m = self.selected().unwrap();
        let Some(other) = self.other_build(m) else {
            return;
        };
        if !self.matches_filters(&self.maps[other]) {
            self.note = "The other build is hidden by your filters".into();
            return;
        }
        let id = m.family().to_owned();
        self.picks.insert(id.clone(), css);
        if !self.maps[other].id.contains(&self.query) {
            // Keep the family selected when switching from a port-only search.
            self.query = id;
            self.refilter();
        } else {
            self.visible[self.selected_index] = other;
            self.reset_map();
        }
    }
}
