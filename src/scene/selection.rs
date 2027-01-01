// SPDX-License-Identifier: GPL-2.0-or-later
//! Camera-independent candidates for the main and reflected views. The groups and
//! their BSP memberships are immutable by the time a scene is first drawn.
use super::*;

#[derive(Default)]
pub(super) struct Candidates {
    row: Option<i32>,
    mask: GroupMask,
}

// An eye outside the directory sees every cluster, including on maps with
// visibility disabled. Keep this distinct from the unbuilt cache (None).
fn row_key(eye: i32, rows: i32) -> i32 {
    if eye >= 0 && eye < rows { eye } else { -1 }
}

#[test]
fn only_directory_rows_have_their_own_keys() {
    assert_eq!(row_key(0, 0), -1);
    assert_eq!(row_key(-2, 32768), -1);
    assert_eq!(row_key(0, 32768), 0);
    assert_eq!(row_key(32767, 32768), 32767);
    assert_eq!(row_key(32768, 32768), -1);
}

impl Candidates {
    // One bit per group for just the latest row, not rows × groups. Don't
    // cache layer toggles, viewing direction, particle range or depth order.
    pub(super) fn select(&mut self, groups: &[Group], vis: &Pvs, eye: i32) {
        let row = row_key(eye, vis.len() as i32);
        if self.row == Some(row) {
            return;
        }
        self.mask.fill(groups, |_, g| {
            g.start != g.end && g.clusters.iter().any(|&c| seen(vis, row, c))
        });
        self.row = Some(row);
    }

    pub(super) fn groups(&self) -> impl Iterator<Item = usize> + '_ {
        self.mask.groups()
    }
}

#[derive(Default)]
pub(super) struct GroupMask(Vec<u64>);

impl GroupMask {
    pub(super) fn bytes_for(groups: usize) -> usize {
        groups.div_ceil(64) * size_of::<u64>()
    }

    pub(super) fn fill(&mut self, groups: &[Group], keep: impl Fn(usize, &Group) -> bool) {
        self.0.clear();
        self.0
            .extend(groups.chunks(64).enumerate().map(|(block, chunk)| {
                let mut mask = 0;
                for (i, g) in chunk.iter().enumerate() {
                    if keep(block * 64 + i, g) {
                        mask |= 1 << i;
                    }
                }
                mask
            }));
    }

    pub(super) fn groups(&self) -> impl Iterator<Item = usize> + '_ {
        // Ascending set bits preserve material batching and tie order for glass.
        self.0
            .iter()
            .copied()
            .enumerate()
            .flat_map(|(block, mut bits)| {
                std::iter::from_fn(move || {
                    if bits == 0 {
                        return None;
                    }
                    let i = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    Some(block * 64 + i)
                })
            })
    }
}
