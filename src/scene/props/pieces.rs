// SPDX-License-Identifier: GPL-2.0-or-later
//! The solid shape of static props. A model's .phy file holds it as convex
//! pieces. Each is placed in the world as a set of planes, like a brush.
use super::*;

pub(crate) struct Piece {
    pub lo: V,
    pub hi: V,
    pub planes: std::ops::Range<usize>,
    pub sound: Footing,
}
#[derive(Default)]
pub(crate) struct Pieces {
    pub list: Vec<Piece>,
    pub planes: Vec<(V, f32)>,
}
struct Hull {
    points: Vec<V>,
    triangles: Vec<[usize; 3]>,
}
const INCH: f32 = 0.0254;
const MOST: usize = 1 << 17;

/// The pieces at the ends of the tree. Inner nodes only bound those below.
/// The checksum isn't compared: maps ship ramps whose model was built once more
/// than its shape, and they are solid in the games they come from.
fn hulls(phy: &[u8]) -> Result<Vec<Hull>> {
    let mut out = vec![];
    let mut at = phy.u(0)?;
    for _ in 0..phy.u(8)?.min(256) {
        let size = phy.u(at)?;
        let solid = phy.span(at + 4, size)?;
        at += 4 + size;
        let head = if solid.span(0, 4)? == b"VPHY" { 28 } else { 0 };
        // Newer compilers pad every record from 16 bytes to 64.
        let wide = head > 0 && solid.h(4)? == 0x101;
        let (root, record) = if wide { (36, 64) } else { (32, 16) };
        let mut stack = vec![head + solid.u(head + root)?];
        while let Some(node) = stack.pop() {
            check(out.len() + stack.len() < 4096, "too many model pieces")?;
            let right = solid.i(node)?;
            if right != 0 {
                check(right > 0, "bad model piece")?;
                stack.extend([node + 28, node + right as usize]);
                continue;
            }
            let ledge = node
                .checked_add_signed(solid.i(node + 4)? as isize)
                .ok_or("bad model piece")?;
            let base = ledge
                .checked_add_signed(solid.i(ledge)? as isize)
                .ok_or("bad model piece")?;
            let count = solid.h(ledge + 12)?;
            let mut slots = BTreeMap::new();
            let mut hull = Hull {
                points: vec![],
                triangles: Vec::with_capacity(count),
            };
            for t in solid
                .span(ledge + record, record * count)?
                .chunks_exact(record)
            {
                let mut corner = [0; 3];
                for (k, c) in corner.iter_mut().enumerate() {
                    let id = t.h(record / 4 * (k + 1))?;
                    *c = match slots.get(&id) {
                        Some(slot) => *slot,
                        None => {
                            // Metres, with the height along -Y.
                            let [x, y, z] = solid.vec3(base + 16 * id)?;
                            hull.points.push([x / INCH, z / INCH, -y / INCH]);
                            slots.insert(id, hull.points.len() - 1);
                            hull.points.len() - 1
                        }
                    };
                }
                hull.triangles.push(corner);
            }
            if hull.points.len() >= 4 {
                out.push(hull);
            }
        }
    }
    Ok(out)
}
fn unit(v: V) -> Option<V> {
    let l = dot(v, v).sqrt();
    (l > 1e-6).then(|| scale(v, 1. / l))
}
impl Pieces {
    /// All faces, the box around them, and planes along the edges. With these
    /// a box that slides past an edge does not catch on empty space: together
    /// they bound exactly where its centre cannot be.
    fn place(&mut self, hull: &Hull, place: &crowd::Place, points: &mut Vec<V>, sound: Footing) {
        points.clear();
        points.extend(hull.points.iter().map(|&p| place.apply(p)));
        let far = |n: V| points.iter().map(|&p| dot(n, p)).fold(f32::MIN, f32::max);
        let start = self.planes.len();
        let add_plane = |planes: &mut Vec<(V, f32)>, n: V, d: f32| {
            // Exact axes keep walls and floors exact.
            let n = match (0..3).find(|&i| n[i].abs() > 0.999_999) {
                Some(i) => from_fn(|k| if k == i { n[i].signum() } else { 0. }),
                None => n,
            };
            if !planes[start..]
                .iter()
                .any(|(m, e)| dot(*m, n) > 0.999_99 && (d - e).abs() < 0.05)
            {
                planes.push((n, far(n)));
            }
        };
        let minus = |a: V, b: V| add(a, scale(b, -1.));
        for &[a, b, c] in &hull.triangles {
            let [a, b, c] = [points[a], points[b], points[c]];
            if let Some(n) = unit(cross(minus(b, a), minus(c, a))) {
                // The side with nothing beyond it is outside. A sheet without
                // thickness has two.
                for n in [n, scale(n, -1.)] {
                    let d = dot(n, a);
                    if far(n) - d < 0.05 {
                        add_plane(&mut self.planes, n, d);
                    }
                }
            }
        }
        let mut lo = [0.; 3];
        let mut hi = [0.; 3];
        for i in 0..3 {
            let axis = |s: f32| -> V { from_fn(|k| if k == i { s } else { 0. }) };
            lo[i] = -far(axis(-1.));
            hi[i] = far(axis(1.));
            add_plane(&mut self.planes, axis(1.), hi[i]);
            add_plane(&mut self.planes, axis(-1.), -lo[i]);
        }
        for t in &hull.triangles {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                // Its neighbour has the same edge the other way round.
                if a > b {
                    continue;
                }
                let edge = minus(points[b], points[a]);
                for i in 0..3 {
                    let axis: V = from_fn(|k| if k == i { 1. } else { 0. });
                    let Some(n) = unit(cross(edge, axis)) else {
                        continue;
                    };
                    for n in [n, scale(n, -1.)] {
                        let d = dot(n, points[a]);
                        if far(n) - d < 0.01 {
                            add_plane(&mut self.planes, n, d);
                        }
                    }
                }
            }
        }
        self.list.push(Piece {
            lo,
            hi,
            planes: start..self.planes.len(),
            sound,
        });
    }
}
/// Every solid static prop, in batches of neighbours in the map's list.
pub(crate) fn pieces(f: &Files) -> Result<Vec<Pieces>> {
    if !f.contains_key("props") {
        return Ok(vec![]);
    }
    let table = PropTable::read(f)?;
    let mut models = BTreeMap::new();
    let mut placed = vec![];
    let mut total = 0;
    for p in table.iter() {
        // SOLID_VPHYSICS. The other kinds are boxes nobody uses for a level.
        if p[30] != 6 {
            continue;
        }
        let name = table.name(p)?;
        let hulls = models.entry(name).or_insert_with_key(|name| {
            let phy = f.get(&format!("{}.phy", name.strip_suffix(".mdl")?))?;
            hulls(phy)
                .inspect_err(|e| eprintln!("{name} is not solid: {e}"))
                .ok()
                .map(|hulls| (hulls, Footing::model(f, name)))
        });
        if let Some((hulls, _)) = hulls {
            total += hulls.len();
            check(total <= MOST, "too many solid pieces of props")?;
            let size = prop_scale(p, table.version)?;
            let place = crowd::Place::new(p.vec3(0)?, p.vec3(12)?, size);
            placed.push((table.name(p)?, place));
        }
    }
    let mut out = vec![];
    out.resize_with(placed.len().div_ceil(256), Pieces::default);
    let (workers, _) = loading::config();
    let jobs = out.iter_mut().zip(placed.chunks(256));
    loading::batches(workers, jobs, |(out, placed)| {
        let mut points = vec![];
        for (name, place) in placed {
            if let Some((hulls, sound)) = &models[name] {
                for hull in hulls {
                    out.place(hull, place, &mut points, *sound);
                }
            }
        }
        Ok(())
    })?;
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn cube(half: f32) -> Hull {
        let points = (0..8)
            .map(|i| from_fn(|k| if i >> k & 1 == 0 { -half } else { half }))
            .collect();
        let mut triangles = vec![];
        for [a, b, c, d] in [
            [0, 1, 3, 2],
            [4, 6, 7, 5],
            [0, 4, 5, 1],
            [2, 3, 7, 6],
            [0, 2, 6, 4],
            [1, 5, 7, 3],
        ] {
            triangles.extend([[a, b, c], [a, c, d]]);
        }
        Hull { points, triangles }
    }
    /// A shape file with these points as one piece, in the old or new layout.
    fn file(hull: &Hull, wide: bool) -> Vec<u8> {
        let record = if wide { 64 } else { 16 };
        let mut ledge = vec![0u8; record];
        let points = record * (1 + hull.triangles.len());
        ledge[..4].copy_from_slice(&(points as i32).to_le_bytes());
        ledge[12] = hull.triangles.len() as u8;
        for t in &hull.triangles {
            let mut row = vec![0u8; record];
            for (k, &c) in t.iter().enumerate() {
                row[record / 4 * (k + 1)] = c as u8;
            }
            ledge.extend(row);
        }
        for &[x, y, z] in &hull.points {
            for v in [x * INCH, -z * INCH, y * INCH, 0.] {
                ledge.extend(v.to_le_bytes());
            }
        }
        let start = 28 + 48 + if wide { 16 } else { 0 };
        let mut solid = vec![0u8; start];
        solid[..4].copy_from_slice(b"VPHY");
        solid[4] = wide as u8;
        solid[5] = 1;
        let root = (start - 28 + ledge.len()) as i32;
        let at = 28 + if wide { 36 } else { 32 };
        solid[at..at + 4].copy_from_slice(&root.to_le_bytes());
        solid.extend(&ledge);
        let mut node = [0u8; 28];
        node[4..8].copy_from_slice(&(-(ledge.len() as i32)).to_le_bytes());
        solid.extend(node);
        let mut out = vec![0u8; 16];
        out[0] = 16;
        out[8] = 1;
        out.extend((solid.len() as i32).to_le_bytes());
        out.extend(solid);
        out
    }
    #[test]
    fn both_layouts_of_a_shape_file_give_the_same_piece() {
        let mut one = cube(16.);
        one.points[7] = [40., 24., 16.];
        for wide in [false, true] {
            let read = hulls(&file(&one, wide)).unwrap();
            assert_eq!(read.len(), 1);
            let mut found = read[0].points.clone();
            let mut points = one.points.clone();
            for list in [&mut found, &mut points] {
                list.sort_by(|a, b| a.partial_cmp(b).unwrap());
            }
            for (a, b) in found.iter().zip(&points) {
                assert!((0..3).all(|i| (a[i] - b[i]).abs() < 1e-3), "{a:?} {b:?}");
            }
            assert_eq!(read[0].triangles.len(), 12);
        }
        assert!(hulls(&file(&one, true)[..200]).is_err());
    }
    #[test]
    fn a_sheet_without_thickness_stays_solid() {
        let sheet = Hull {
            points: vec![[0., 0., 8.], [64., 0., 8.], [64., 64., 8.], [0., 64., 8.]],
            triangles: vec![[0, 1, 2], [0, 2, 3], [0, 2, 1], [0, 3, 2]],
        };
        let mut out = Pieces::default();
        let here = crowd::Place::new([0.; 3], [0.; 3], [1.; 3]);
        out.place(&sheet, &here, &mut vec![], Footing::Wood);
        let planes = &out.planes[out.list[0].planes.clone()];
        assert!(planes.contains(&([0., 0., 1.], 8.)));
        assert!(planes.contains(&([0., 0., -1.], -8.)));
    }
    #[test]
    #[ignore = "requires installed maps"]
    fn models_that_maps_bring_along_are_solid() {
        // Old and new layout, and shapes with another checksum than the model.
        for map in ["surf_nuclear", "surf_kitsune2", "surf_lt_omnific"] {
            let (f, _) = crate::maps::load_level(map, false, true).unwrap();
            let shapes = f.iter().filter(|(name, _)| name.ends_with(".phy"));
            let (mut count, mut bad) = (0, vec![]);
            for (name, phy) in shapes.filter(|(_, phy)| !phy.is_empty()) {
                count += 1;
                if hulls(phy).is_err() {
                    bad.push(name);
                }
            }
            assert!(count > 0 && bad.is_empty(), "{map}: {count} {bad:?}");
            let made: usize = pieces(&f).unwrap().iter().map(|b| b.list.len()).sum();
            assert!(made > 0, "{map}");
        }
    }
    #[test]
    fn a_straight_box_needs_six_planes_and_a_turned_one_its_edges() {
        let mut out = Pieces::default();
        let place = |angles, size| crowd::Place::new([100., 0., 8.], angles, size);
        out.place(
            &cube(16.),
            &place([0.; 3], [2., 1., 1.]),
            &mut vec![],
            Footing::Metal,
        );
        assert_eq!(out.list[0].sound, Footing::Metal);
        assert_eq!(out.list[0].planes.len(), 6);
        assert_eq!(out.list[0].lo, [68., -16., -8.]);
        assert_eq!(out.list[0].hi, [132., 16., 24.]);
        out.place(
            &cube(16.),
            &place([0., 45., 0.], [1.; 3]),
            &mut vec![],
            Footing::Metal,
        );
        // Upright sides, and the box around them.
        assert_eq!(out.list[1].planes.len(), 10);
        assert!((out.list[1].hi[0] - 100. - 16. * 2f32.sqrt()).abs() < 1e-3);
        out.place(
            &cube(16.),
            &place([20., 30., 10.], [1.; 3]),
            &mut vec![],
            Footing::Metal,
        );
        // No plane may cut off a corner, and each must touch one.
        let piece = &out.list[2];
        assert!(piece.planes.len() > 12);
        let at = place([20., 30., 10.], [1.; 3]);
        for (n, d) in &out.planes[piece.planes.clone()] {
            let reach = cube(16.)
                .points
                .iter()
                .map(|&p| dot(*n, at.apply(p)))
                .fold(f32::MIN, f32::max);
            assert!((reach - d).abs() < 1e-3, "{n:?} {d} {reach}");
        }
    }
}
