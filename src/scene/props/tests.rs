// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

#[test]
fn expansion_respects_mesh_order_transform_and_baked_boundaries() {
    let (mut files, mut mesh) = fixture(&[255, 0, 0, 0, 0, 0, 255, 0], 4);
    files.insert("@version".into(), vec![20]);
    let mut header = vec![0; 12];
    header[8] = 123;
    files.insert("unit.mdl".into(), header);
    for (i, v) in mesh.verts.iter_mut().enumerate() {
        v.pos = [1., 2., i as f32];
        v.uv = [0.75, i as f32];
        v.colour = [0., 0., 1.];
    }
    let meshes = [mesh];
    let instances: Vec<_> = (0..63)
        .map(|id| Instance {
            name: "unit.mdl".into(),
            light_origin: None,
            pos: [id as f32, 0., 1.],
            angles: [0., 90., 0.],
            scale: [2., 3., 4.],
            clusters: vec![],
            train: None,
        })
        .collect();
    let vis = Pvs::default();
    let lighting = Lighting {
        files: &files,
        vis: &vis,
        static_count: 1,
        sun: None,
        lights: &[],
    };
    for lanes in [1, 2, 4, 8] {
        let mut jobs: Vec<_> = instances
            .iter()
            .enumerate()
            .map(|(id, instance)| Placement {
                id,
                instance,
                meshes: &meshes,
                vertices: 2,
                cube: [[0.125, 0.25, 0.5]; 6],
                probe: instance.pos,
                cluster: -1,
                baked: false,
            })
            .collect();
        let mut out = vec![Vertex::default(); jobs.len() * 2];
        lighting.expand(&mut jobs, &mut out, lanes).unwrap();
        for (i, pair) in out.as_chunks::<2>().0.iter().enumerate() {
            assert_eq!(jobs[i].baked, i == 0);
            for (j, v) in pair.iter().enumerate() {
                assert!((v.pos[0] - (i as f32 - 6.)).abs() < 1e-5 && (v.pos[1] - 2.).abs() < 1e-5);
                assert_eq!(v.pos[2], 1. + 4. * j as f32);
                assert_eq!(v.uv, [0.75, j as f32]);
                assert_eq!(v.normal, [0, 0, 127, 0]);
                assert_eq!(
                    v.colour,
                    if i == 0 {
                        [[2., 0., 0.], [0., 0., 2.]][j]
                    } else {
                        [0.125, 0.25, 0.5]
                    }
                );
            }
        }
        assert!(lighting.expand(&mut jobs, &mut out[1..], lanes).is_err());
    }
}

/// An archive with one stored file.
fn zip(name: &[u8], data: &[u8]) -> Vec<u8> {
    let mut zip = vec![0; 30];
    zip[..4].copy_from_slice(b"PK\x03\x04");
    zip[26] = name.len() as u8;
    zip.extend(name);
    zip.extend(data);
    let directory = zip.len();
    let mut entry = [0; 46];
    entry[..4].copy_from_slice(b"PK\x01\x02");
    entry[20..24].copy_from_slice(&(data.len() as u32).to_le_bytes());
    entry[24..28].copy_from_slice(&(data.len() as u32).to_le_bytes());
    entry[28] = name.len() as u8;
    zip.extend(entry);
    zip.extend(name);
    let mut end = [0; 22];
    end[..4].copy_from_slice(b"PK\x05\x06");
    end[8] = 1;
    end[10] = 1;
    end[12] = (entry.len() + name.len()) as u8;
    end[16..20].copy_from_slice(&(directory as u32).to_le_bytes());
    zip.extend(end);
    zip
}
#[test]
fn the_solid_shape_of_an_embedded_model_is_kept() {
    let mut files = Files::new();
    index_zip(&mut files, zip(b"models/a.phy", b"shape")).unwrap();
    crate::pack::fetch_embedded(&mut files, "models/a.phy").unwrap();
    assert_eq!(files["models/a.phy"], b"shape");
}

// Small, synthetic VHV inside a stored ZIP member; no game files needed.
fn fixture(samples: &[u8], stride: u32) -> (Files, Mesh) {
    let mut vhv = vec![0; 68];
    for (off, word) in [
        (0, 2_u32),
        (4, 123),
        (12, stride),
        (16, 2),
        (20, 1),
        (44, 2),
        (48, 68),
    ] {
        vhv[off..off + 4].copy_from_slice(&word.to_le_bytes());
    }
    vhv.extend_from_slice(samples);
    let zip = zip(b"sp_hdr_0.vhv", &vhv);
    let mut files = Files::new();
    index_zip(&mut files, zip).unwrap();
    let mesh = Mesh {
        material: 0,
        verts: vec![Vertex::default(); 2],
        indices: vec![],
        mesh_id: 0,
        bake_order: vec![1, 0],
    };
    (files, mesh)
}

#[test]
fn light_records_are_instance_specific_and_use_strip_remap() {
    let (f, mesh) = fixture(&[255, 0, 0, 42, 0, 0, 255, 1], 4);
    let meshes = std::slice::from_ref(&mesh);
    assert!(Baked::read(&f, 0, 456, meshes).is_err());
    assert!(Baked::read(&f, 1, 123, meshes).is_err());
    let light = Baked::read(&f, 0, 123, meshes).unwrap();
    let mut out = mesh.verts.clone();
    light.apply(0, &mesh, &mut out);
    assert_eq!(out[1].colour, [0., 0., 2.]);
    assert_eq!(out[0].colour, [2., 0., 0.]);
    assert_eq!(out[1].light, [-3., -3.]);
}

#[test]
fn baked_basis_averages_colour_not_alpha() {
    let (f, mesh) = fixture(
        &[255, 0, 0, 51, 0, 255, 0, 10, 0, 0, 255, 111].repeat(2),
        12,
    );
    let light = Baked::read(&f, 0, 123, std::slice::from_ref(&mesh)).unwrap();
    let mut out = mesh.verts.clone();
    light.apply(0, &mesh, &mut out);
    assert!(out[1].colour.iter().all(|c| (c - 2. / 3.).abs() < 1e-6));
}

#[test]
fn truncated_or_wrong_mesh_falls_back() {
    let (f, mesh) = fixture(&[0; 7], 4);
    assert!(Baked::read(&f, 0, 123, &[mesh]).is_err());
    let (f, mut mesh) = fixture(&[0; 8], 4);
    mesh.bake_order.pop();
    assert!(Baked::read(&f, 0, 123, &[mesh]).is_err());
}

/// Two walls across X at 0 and 100 make three areas: 5, 6 and 7.
fn three_areas() -> Files {
    let mut f = Files::new();
    let mut planes = vec![];
    for x in [0f32, 100.] {
        for v in [1f32, 0., 0., x] {
            planes.extend(v.to_le_bytes());
        }
        planes.extend(0i32.to_le_bytes());
    }
    let mut nodes = vec![];
    for [plane, front, back] in [[0i32, 1, -1], [1, -3, -2]] {
        for v in [plane, front, back] {
            nodes.extend(v.to_le_bytes());
        }
        nodes.extend([0; 20]);
    }
    let mut leaves = vec![0u8; 3 * 32];
    for (i, c) in [5u8, 6, 7].into_iter().enumerate() {
        leaves[i * 32 + 4] = c;
    }
    f.insert("1".into(), planes);
    f.insert("5".into(), nodes);
    f.insert("10".into(), leaves);
    f
}
#[test]
fn a_box_reaches_into_every_area_it_touches() {
    let f = three_areas();
    let areas = |x: f32, yaw: f32, size: V| {
        let place = crowd::Place::new([x, 0., 0.], [0., yaw, 0.], size);
        let (middle, edges) = place.span(([-10., -1., -1.], [10., 1., 1.]));
        let mut out = vec![6];
        reach(&f, middle, edges, &mut out).unwrap();
        out.sort_unstable();
        out
    };
    assert_eq!(areas(50., 0., [1.; 3]), [6]);
    assert_eq!(areas(50., 0., [6., 1., 1.]), [5, 6, 7], "stretched");
    assert_eq!(areas(50., 90., [6., 1., 1.]), [6], "turned along the walls");
    assert_eq!(areas(90., 0., [1.; 3]), [6, 7], "flush with a wall");
}
#[test]
fn models_are_listed_everywhere_they_reach_except_in_the_sky() {
    let mut s = Scene::menu();
    let group = |clusters: Vec<i32>, sky_layer| Group {
        material: 0,
        prop: true,
        sky_layer,
        clusters,
        start: 0,
        end: 0,
    };
    let first = s.groups.len();
    s.groups.extend([
        group(vec![6], false),
        group(vec![6], false),
        group(vec![-1], true),
        group(vec![-1], false),
    ]);
    // Everybody sees everybody. Without a table there is nothing to complete.
    let long = |groups| (groups, [50., 0., 0.], [[60., 0., 0.], [0.; 3], [0.; 3]]);
    let boxes = || {
        let at = |a, b| long(first + a..first + b);
        vec![at(0, 2), at(2, 3), at(3, 4)]
    };
    let lists = |s: &Scene| -> Vec<Vec<i32>> {
        let mut lists: Vec<_> = s.groups[first..]
            .iter()
            .map(|g| g.clusters.clone())
            .collect();
        lists.iter_mut().for_each(|l| l.sort_unstable());
        lists
    };
    s.complete(&three_areas(), boxes()).unwrap();
    assert_eq!(lists(&s), [vec![6], vec![6], vec![-1], vec![-1]]);
    let mut table = 8i32.to_le_bytes().to_vec();
    table.extend([68i32.to_le_bytes(); 16].concat());
    table.push(255);
    s.vis = Pvs::decode(&table, 1).unwrap();
    s.complete(&three_areas(), boxes()).unwrap();
    assert_eq!(
        lists(&s),
        [vec![5, 6, 7], vec![5, 6, 7], vec![-1], vec![-1]]
    );
}
