// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Action, Entry, Studio};
use crate::{pack::Result, video::Event};
use std::time::{Duration, Instant};

type Rect = [f32; 4];
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum Hit {
    None,
    Row(usize),
    Open,
    Next,
    Close,
}

pub(crate) struct Layout {
    pub panel: Rect,
    pub list: Rect,
    pub photo: Rect,
    pub open: Rect,
    pub next: Rect,
    pub close: Rect,
    pub rows: usize,
    pub step: f32,
}
impl Layout {
    pub fn new([w, h]: [f32; 2]) -> Self {
        let width = (w - 34.).min(1190.);
        let height = (h - 32.).min(835.);
        let x = ((w - width) * 0.5).round();
        let y = ((h - height) * 0.5).round();
        let side = (width * 0.39).round();
        let left = x + width - side - 20.;
        let step = if h < 560. { 31. } else { 40. };
        let rows = ((height - 134.) / step).floor().max(1.) as usize;
        let top = y + 88.;
        let ph = (side * 9. / 16.).min(height - 278.);
        let pw = ph * 16. / 9.;
        Self {
            panel: [x, y, width, height],
            list: [x + 20., top, width - side - 60., step * rows as f32],
            photo: [left + (side - pw) * 0.5, top, pw, ph],
            open: [left, y + height - 131., side, 37.],
            next: [left, y + height - 86., side, 42.],
            close: [x + width - 126., y + 16., 106., 36.],
            rows,
            step,
        }
    }
    fn hit(&self, [x, y]: [f32; 2], first: usize, count: usize) -> Hit {
        let inside = |[a, b, w, h]: Rect| x >= a && x < a + w && y >= b && y < b + h;
        if inside(self.close) {
            Hit::Close
        } else if inside(self.next) {
            Hit::Next
        } else if inside(self.open) {
            Hit::Open
        } else if inside(self.list) {
            let i = first + ((y - self.list[1]) / self.step) as usize;
            if i < count { Hit::Row(i) } else { Hit::None }
        } else {
            Hit::None
        }
    }
}

pub(crate) struct Sheet {
    pub first: usize,
    pub selected: usize,
    pub hover: Hit,
    pub preview: bool,
    pub draft_preview: bool,
    pub current: Option<usize>,
    pub next: Option<usize>,
    pub complete: usize,
    pub drafts: bool,
}
impl Sheet {
    fn new(entries: &[Entry], current: Option<usize>, drafts: bool, rows: usize) -> Self {
        let next = entries.iter().position(|e| !e.done);
        let selected = current.or(next).unwrap_or(0);
        let mut s = Self {
            first: selected.saturating_sub(rows / 2),
            selected,
            hover: Hit::None,
            preview: false,
            draft_preview: false,
            current,
            next,
            complete: entries.iter().filter(|e| e.done).count(),
            drafts,
        };
        s.keep_visible(rows, entries.len());
        s
    }
    fn keep_visible(&mut self, rows: usize, n: usize) {
        self.first = self
            .first
            .min(self.selected)
            .max((self.selected + 1).saturating_sub(rows))
            .min(n.saturating_sub(rows));
    }
    fn event(&mut self, e: &Event, layout: &Layout, at: [f32; 2], n: usize) -> Option<Action> {
        let mut hit = Hit::None;
        match e.kind {
            1 => return Some(Action::Quit),
            2 => {
                let move_by = |i: usize, d: isize| i.saturating_add_signed(d).min(n - 1);
                match e.key {
                    67 => return Some(Action::Quit),
                    41 | 43 if e.clicks == 0 => hit = Hit::Close,
                    40 if e.clicks == 0 => hit = Hit::Open,
                    17 if e.clicks == 0 => hit = Hit::Next,
                    82 => self.selected = move_by(self.selected, -1),
                    81 => self.selected = move_by(self.selected, 1),
                    75 => self.selected = move_by(self.selected, -(layout.rows as isize)),
                    78 => self.selected = move_by(self.selected, layout.rows as isize),
                    74 => self.selected = 0,
                    77 => self.selected = n - 1,
                    _ => return None,
                }
                self.keep_visible(layout.rows, n);
                self.hover = Hit::None;
            }
            5 => self.hover = layout.hit(at, self.first, n),
            6 if e.key == 1 => hit = layout.hit(at, self.first, n),
            8 => {
                self.first = self
                    .first
                    .saturating_add_signed((-e.dy * 3.).round() as isize)
                    .min(n.saturating_sub(layout.rows));
                self.hover = Hit::None;
            }
            _ => (),
        }
        match hit {
            Hit::Close => Some(Action::Resume),
            Hit::Open => Some(Action::Jump(self.selected)),
            Hit::Next => self.next.map(Action::Jump),
            Hit::Row(i) => {
                self.selected = i;
                (e.clicks >= 2).then_some(Action::Jump(i))
            }
            _ => None,
        }
    }
}
impl Studio<'_> {
    pub(super) fn sheet(&mut self, entries: &[Entry], current: Option<usize>) -> Result<Action> {
        self.gpu.focus(true);
        let mut layout = Layout::new(self.gpu.canvas());
        let mut sheet = Sheet::new(entries, current, self.drafts, layout.rows);
        let mut loaded = None;
        let mut changed = Instant::now();
        loop {
            let size = self.gpu.canvas();
            let rows = layout.rows;
            layout = Layout::new(size);
            if layout.rows != rows {
                sheet.keep_visible(layout.rows, entries.len());
            }
            let old = sheet.selected;
            while let Some(e) = self.events.next(self.gpu) {
                let point = if matches!(e.kind, 5 | 6) {
                    self.gpu.photo_pointer(e.x, e.y)
                } else {
                    [-1.; 2]
                };
                if let Some(a) = sheet.event(&e, &layout, point, entries.len()) {
                    self.gpu.focus(self.drafts);
                    return Ok(a);
                }
            }
            if old != sheet.selected {
                changed = Instant::now();
                sheet.preview = false;
                sheet.draft_preview = false;
                loaded = None;
            }
            if loaded != Some(sheet.selected) && changed.elapsed() >= Duration::from_millis(45) {
                loaded = Some(sheet.selected);
                let item = &entries[sheet.selected];
                sheet.preview = item.previous.as_ref().is_some_and(|take| {
                    let path = self
                        .root
                        .join(&item.id)
                        .join(format!("take-{:04}/preview.png", take.number));
                    path.to_str().is_some_and(|s| self.gpu.photo_thumbnail(s))
                });
                // Manual review may show a draft without counting it as done.
                if !self.drafts && item.previous.is_none() {
                    let folder = std::path::Path::new(crate::paths::screenshots())
                        .join("photo-drafts")
                        .join(&item.id);
                    if let Some(draft) = super::storage::latest(&folder) {
                        let path = folder.join(format!("take-{:04}/preview.png", draft.number));
                        sheet.draft_preview =
                            path.to_str().is_some_and(|s| self.gpu.photo_thumbnail(s));
                        sheet.preview = sheet.draft_preview;
                    }
                }
            }
            self.ui.resize(size);
            self.ui.photo_sheet(entries, &sheet, &layout);
            self.gpu.render_browser(true, &self.ui.verts)?;
            std::thread::sleep(Duration::from_millis(6));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::photos::Entry;
    #[test]
    fn long_list_scroll_and_jump_keep_all_unfinished_rows() {
        let entries: Vec<_> = (0..1676)
            .map(|i| Entry {
                id: i.to_string(),
                name: i.to_string(),
                local: true,
                previous: None,
                done: i % 3 == 0,
                #[cfg(feature = "menu-web")]
                offer: None,
            })
            .collect();
        let layout = Layout::new([1280., 720.]);
        let mut sheet = Sheet::new(&entries, Some(900), false, layout.rows);
        assert!(sheet.selected >= sheet.first && sheet.selected < sheet.first + layout.rows);
        let mut key = Event::sample(0, 2, "");
        key.key = 77;
        sheet.event(&key, &layout, [0.; 2], entries.len());
        assert_eq!(sheet.first + layout.rows, entries.len());
        key.key = 17;
        assert_eq!(
            sheet.event(&key, &layout, [0.; 2], entries.len()),
            Some(Action::Jump(1))
        );
        let mut q = std::collections::VecDeque::new();
        super::super::reorder(&mut q, &entries, 900);
        assert_eq!(q.pop_front(), Some(900));
        assert_eq!(q.front(), Some(&901));
        assert_eq!(q.back(), Some(&899));
        assert_eq!(q.len(), entries.iter().filter(|m| !m.done).count());
    }
    #[test]
    fn next_is_first_unfinished_not_the_selected_retake() {
        let mut entries: Vec<_> = (0..5)
            .map(|i| Entry {
                id: i.to_string(),
                name: i.to_string(),
                local: true,
                previous: None,
                done: i != 2,
                #[cfg(feature = "menu-web")]
                offer: None,
            })
            .collect();
        for size in [[720., 405.], [1280., 720.], [3840., 2160.]] {
            let l = Layout::new(size);
            assert!(l.photo[1] + l.photo[3] + 48. < l.open[1]);
            let mut s = Sheet::new(&entries, Some(4), false, l.rows);
            let mut click = Event::sample(0, 6, "");
            click.key = 1;
            let [x, y, _, _] = l.next;
            assert_eq!(
                s.event(&click, &l, [x + 4., y + 8.], 5),
                Some(Action::Jump(2))
            );
            let [x, y, _, _] = l.list;
            assert_eq!(s.event(&click, &l, [x + 2., y + 3.], 5), None);
            assert_eq!(s.selected, 0);
            let mut end = Event::sample(0, 2, "");
            end.key = 77;
            s.event(&end, &l, [0.; 2], 5);
            assert_eq!(s.selected, 4);
        }
        entries[2].done = true;
        assert_eq!(Sheet::new(&entries, None, false, 4).next, None);
    }
}
