// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

// VTF 7.2, RGBA8888, no thumbnail. A 2D record has one 1x1 pixel
// per frame. A cube has six faces and two mips, smallest mip first.
fn vtf(markers: &[u8], cube: bool) -> Vec<u8> {
    let mut d = vec![0u8; 80];
    d[..4].copy_from_slice(b"VTF\0");
    d[4] = 7;
    d[8] = 2;
    d[12] = 80;
    d[16] = if cube { 2 } else { 1 };
    d[18] = d[16];
    d[24] = if cube { 1 } else { markers.len() as u8 };
    d[56] = if cube { 2 } else { 1 };
    d[57..61].fill(255);
    d[63] = 1;
    if cube {
        assert_eq!(markers.len(), 6);
        d[21] = 0x40;
        d[26..28].fill(255); // six faces, no legacy sphere map
    }
    for &c in markers {
        d.extend([c; 4]);
    }
    if cube {
        for &c in markers {
            d.extend([c + 10; 16]);
        }
    }
    d
}

// Synthetic already-indexed, uncompressed BSP pak member. The VTF is
// initially inaccessible to Library::get until Resolver requests it.
fn embedded(files: &mut Files, stem: &str, data: Vec<u8>) {
    let name = format!("materials/qa/{stem}.vtf");
    let pak = files.entry("@pak".into()).or_default();
    let local = pak.len();
    pak.resize(local + 30, 0);
    pak[local..local + 4].copy_from_slice(b"PK\x03\x04");
    pak.extend_from_slice(&data);

    let dir = pak.len();
    pak.resize(dir + 46, 0);
    pak[dir..dir + 4].copy_from_slice(b"PK\x01\x02");
    for (off, value) in [(20, data.len()), (24, data.len()), (42, local)] {
        pak[dir + off..dir + off + 4].copy_from_slice(&(value as u32).to_le_bytes());
    }
    files.insert(
        format!("@asset/{name}"),
        (dir as u32).to_le_bytes().to_vec(),
    );
    files.insert(name, vec![]);
}

#[test]
fn paired_terrain_resolves_patch_and_lazy_dependencies() {
    let mut files = Files::from([
        (
            "materials/qa/pair.vmt".into(),
            br#"Patch {
                include "materials/QA/layers.vmt"
                replace { "$envmap" "QA/probe" }
            }"#
            .to_vec(),
        ),
        (
            "materials/qa/layers.vmt".into(),
            br#"WorldVertexTransition {
                "$basetexture" "QA/soil"
                "$basetexture2" "qa/rock"
                "$bumpmap" "qa/n1"
                "$bumpmap2" "qa/n2"
                "$blendmodulatetexture" "qa/blend"
                "$envmap" "env_cubemap"
                "$envmapmask" "qa/mask"
                "$detail" "qa/detail"
                "$seamless_scale" "0.125"
                "$envmaptint" "[0.25 0.5 0.75]"
            }"#
            .to_vec(),
        ),
    ]);
    for (stem, marker) in [
        ("soil", 11),
        ("rock", 22),
        ("n1", 33),
        ("n2", 44),
        ("blend", 55),
        ("mask", 66),
        ("detail", 77),
    ] {
        embedded(&mut files, stem, vtf(&[marker], false));
    }
    embedded(&mut files, "probe", vtf(&[1, 2, 3, 4, 5, 6], true));

    // Every referenced name is indexed in the synthetic Files map.
    crate::mounts::resolve(&mut files, &["qa/pair".into()], &[]).unwrap();
    for stem in [
        "soil", "rock", "n1", "n2", "blend", "mask", "detail", "probe",
    ] {
        assert!(
            !files[&format!("materials/qa/{stem}.vtf")].is_empty(),
            "resolver missed {stem}"
        );
    }

    let mut lib = Library::new();
    let id = lib.get(&files, "qa/pair").unwrap();
    let m = lib.materials[id];
    let s = m.surface;
    assert_eq!(m.mode, 7);
    assert_eq!(s.params[0] as u32, 1 | 2 | 4 | 8 | 256 | 4096 | 8192);
    assert_eq!(s.params[1], 0.125);
    assert_eq!(&s.reflection[..3], &[0.25, 0.5, 0.75]);

    for (tex, marker) in [
        (m.diffuse, 11),
        (m.second, 22),
        (m.normal, 33),
        (s.normal2, 44),
        (s.blend, 55),
        (s.mask, 66),
        (s.detail, 77),
    ] {
        assert_eq!(lib.textures[tex as usize].levels[0], [marker; 4]);
    }

    let cube = &lib.textures[s.probe as usize];
    assert_eq!((cube.w, cube.h, cube.fmt), (2, 2, CUBE));
    assert_eq!(cube.levels.len(), 12);
    for (face, levels) in cube.levels.as_chunks::<2>().0.iter().enumerate() {
        // GPU upload is face-major, largest mip first.
        assert_eq!(levels[0], [11 + face as u8; 16]);
        assert_eq!(levels[1], [1 + face as u8; 4]);
    }
    let count = lib.textures.len();
    assert_eq!(lib.get(&files, "MATERIALS/QA/PAIR.VMT").unwrap(), id);
    assert_eq!(lib.textures.len(), count);
}

#[test]
fn two_sided_glass_keeps_the_same_alpha_path_and_additive_does_not() {
    let flags = |extra: &str| {
        let vmt = format!("LightmappedGeneric {{ $basetexture qa/g $translucent 1 {extra} }}");
        let f = Files::from([
            ("materials/qa/pane.vmt".into(), vmt.into_bytes()),
            ("materials/qa/g.vtf".into(), vtf(&[80], false)),
        ]);
        let mut lib = Library::new();
        let i = lib.get(&f, "qa/pane").unwrap();
        let m = lib.materials[i];
        assert!(m.alpha);
        let bits = m.surface.params[0] as u32;
        (bits & (1 << 20) != 0, bits & (1 << 22) != 0, m.additive)
    };
    assert_eq!(flags(""), (true, false, false));
    assert_eq!(flags("$nocull 1"), (true, true, false));
    assert_eq!(flags("$additive 1"), (false, false, true));
}

#[test]
fn optional_layers_do_not_enable_missing_samplers() {
    let files = Files::from([
        (
            "materials/qa/plain.vmt".into(),
            br#"WorldVertexTransition {
                "$basetexture" "qa/base"
                "$basetexture2" "qa/base"
                "$bumpmap" "qa/normal"
                "$bumpmap2" "qa/missing"
                "$blendmodulatetexture" "qa/missing"
                "$envmap" "env_cubemap"
                "$envmapmask" "qa/broken"
                "$basealphaenvmapmask" "1"
                "$detail" "qa/missing"
            }"#
            .to_vec(),
        ),
        ("materials/qa/base.vtf".into(), vtf(&[21], false)),
        ("materials/qa/normal.vtf".into(), vtf(&[42], false)),
        ("materials/qa/broken.vtf".into(), vec![0]),
    ]);
    let mut lib = Library::new();
    let id = lib.get(&files, "qa/plain").unwrap();
    let m = lib.materials[id];
    let s = m.surface;
    assert_eq!(m.diffuse, m.second);
    assert_ne!(m.normal, 1);
    assert_eq!(s.normal2, m.normal);
    assert_eq!((s.blend, s.probe, s.mask, s.detail), (0, 0, 0, 0));
    assert_eq!(s.params[0] as u32, 1 | 16 | 4096);
    assert_eq!(lib.textures[2].fmt, CUBE);
    assert_eq!(lib.textures[2].levels.len(), 6);
}

#[test]
fn two_texture_distance_controls_fade_and_frame_independently() {
    // P279/P286: mean of the flicker envelope minus distance; the frame
    // ramp has the opposite subtraction order and its own proximity rate.
    let text = br#"UnlitTwoTexture {
        $basetexture qa/slides
        $texture2 qa/slides
        $bias 24
        $flicker 0 // placeholder: the proxy assignment takes precedence
        Proxies {
            GaussianNoise { minval 0.8 maxval 1 resultVar $flicker }
            PlayerProximity { scale 0.0009 resultVar $fade }
            Subtract { srcVar1 $flicker srcVar2 $fade resultVar $low }
            Add { srcVar1 $low srcVar2 0.1 resultVar $high }
            Sine { sineMin $low sineMax $high sinePeriod 2 resultVar $alpha }
            PlayerProximity { scale 0.2 resultVar $travel }
            Subtract { srcVar1 $travel srcVar2 $bias resultVar $index }
            Clamp { srcVar1 $index min 0 max 30 resultVar $frame }
        }
    }"#;
    let v = Vmt::parse(text, false).unwrap();
    assert_eq!(v.frame, [0.2, 24., 0., 30.]);
    assert_eq!(v.proximity, [0.9, 0.0009, 2., 0.]);
    let files = Files::from([
        ("materials/qa/panel.vmt".into(), text.to_vec()),
        ("materials/qa/slides.vtf".into(), vtf(&[17; 31], false)),
    ]);
    let mut lib = Library::new();
    let id = lib.get(&files, "qa/panel").unwrap();
    let panel = lib.materials[id];
    assert_eq!(panel.surface.sequence, 31);
    assert_eq!(panel.surface.emission, v.frame);
    assert_eq!(panel.surface.phase, v.proximity);
}

#[test]
fn proxy_priority() {
    let text = br#"WorldVertexTransition {
        WorldVertexTransition_DX8 {
            Proxies {
                AnimatedTexture { animatedtextureframerate 99 }
                TextureScroll { texturescrollrate 99 }
            }
        }
        Proxies {
            AnimatedTexture {
                animatedtexturevar "$basetexture"
                animatedtextureframerate 2
            }
            TextureScroll {
                texturescrollvar "$basetexturetransform"
                texturescrollrate 1
                texturescrollangle 0
            }
        }
        WorldVertexTransition_DX9 {
            Proxies {
                AnimatedTexture { animatedtextureframerate 6 }
                TextureScroll { texturescrollrate 3 }
            }
        }
        WorldVertexTransition_HDR_DX9 {
            Proxies {
                AnimatedTexture { animatedtextureframerate 12 }
                TextureScroll { texturescrollrate 5 }
            }
        }
    }"#;
    for (hdr, fps, rate) in [(false, 6., 3.), (true, 12., 5.)] {
        let v = Vmt::parse(text, hdr).unwrap();
        assert_eq!(v.param("animatedtexturevar"), Some("$basetexture"));
        assert_eq!(v.value("animatedtextureframerate", 0.), fps, "hdr={hdr}");
        assert_eq!(v.scroll(), [rate, 0.], "hdr={hdr}");
    }
}

#[test]
fn diffuse_sequence_is_contiguous_and_distinct_from_static_use() {
    let files = Files::from([
        (
            "materials/qa/static.vmt".into(),
            br#"UnlitGeneric {
                "$basetexture" "qa/frames"
                Proxies {
                    AnimatedTexture {
                        animatedtexturevar "$bumpmap"
                        animatedtextureframerate 12
                    }
                }
            }"#
            .to_vec(),
        ),
        (
            "materials/qa/animated.vmt".into(),
            br#"UnlitGeneric {
                "$basetexture" "qa/frames"
                "$additive" "1"
                Proxies {
                    AnimatedTexture {
                        animatedtexturevar "$basetexture"
                        animatedtextureframerate 12
                    }
                }
            }"#
            .to_vec(),
        ),
        ("materials/qa/frames.vtf".into(), vtf(&[31, 32, 33], false)),
    ]);

    let mut lib = Library::new();
    let still = lib.get(&files, "qa/static").unwrap();
    let animated = lib.get(&files, "qa/animated").unwrap();
    let a = lib.materials[still];
    let b = lib.materials[animated];

    assert_eq!((a.surface.sequence, a.surface.fps), (1, 0.));
    assert_eq!((b.surface.sequence, b.surface.fps), (3, 12.));
    assert_eq!(b.frames, 1); // normal animation is independent
    assert!(b.alpha && b.additive);
    assert_ne!(b.diffuse, a.diffuse);
    for frame in 0..3 {
        assert_eq!(
            lib.textures[b.diffuse as usize + frame].levels[0],
            [31 + frame as u8; 4]
        );
    }
}

#[test]
fn emissive_flow_is_signed_and_uses_its_own_channels() {
    let mut files = Files::from([(
        "materials/qa/e.vmt".into(),
        br#"VertexLitGeneric {
        "$emissiveblendenabled" "1" "$additive" "1"
        "$emissiveblendbasetexture" "qa/a" "$emissiveblendflowtexture" "qa/b"
        "$emissiveblendtexture" "qa/c" "$emissiveblendscrollvector" "[-0.25 0.125]"
        "$emissiveblendstrength" "0.5" "$emissiveblendtint" "[1 2 3]"
    }"#
        .to_vec(),
    )]);
    for (i, key) in ["a", "b", "c"].into_iter().enumerate() {
        embedded(&mut files, key, vtf(&[10 + i as u8], false));
    }
    crate::mounts::resolve(&mut files, &["qa/e".into()], &[]).unwrap();
    let mut lib = Library::new();
    let id = lib.get(&files, "qa/e").unwrap();
    let m = lib.materials[id];
    assert_eq!(m.mode, 13);
    assert!(m.additive && m.alpha);
    assert_eq!(m.scroll, [-0.25, 0.125]);
    assert_eq!(m.tint, [0.5, 1., 1.5, 1.]);
    assert_eq!(
        [m.diffuse, m.second, m.surface.detail].map(|id| lib.textures[id as usize].levels[0][0]),
        [10, 11, 12]
    );
}

#[test]
fn baked_effects_allow_a_real_texture_without_a_material_script() {
    let mut files = Files::from([
        ("@level".into(), b"surf_boreas".to_vec()),
        (
            "materials/effects/tesla_glow.vtf".into(),
            vtf(&[111], false),
        ),
    ]);
    crate::mounts::resolve(&mut files, &["effects/tesla_glow".into()], &[]).unwrap();
    let mut lib = Library::new();
    let id = lib.particle_image(&files, "effects/tesla_glow").unwrap();
    assert_eq!(lib.textures[id as usize].levels[0][0], 111);
    assert!(lib.get(&files, "effects/tesla_glow").is_err());
}
#[test]
fn water_underside_uses_parent_and_preserves_separate_clocks() {
    let mut f=Files::from([("materials/qa/water.vmt".into(),br#"Water {
        "$bottommaterial" "qa/water_beneath.vmf"
        "$basetexture" "qa/base" "$normalmap" "qa/n" "$fogcolor" {10 24 34}
        "$refracttint" "{240 240 255}"
        Proxies {
            AnimatedTexture { animatedtexturevar "$basetexture" animatedtextureframerate 24 }
            AnimatedTexture { animatedtextureframerate 12 animatedtexturevar "$bumpmap" }
            TextureScroll { texturescrollvar "$bumptransform" texturescrollrate .4 texturescrollangle 0 }
        }
    }"#.to_vec())]);
    embedded(&mut f, "base", vtf(&[42, 43], false));
    embedded(&mut f, "n", vtf(&[60, 61, 62], false));
    crate::mounts::resolve(
        &mut f,
        &["qa/water_beneath.vmf".into(), "qa/water".into()],
        &[],
    )
    .unwrap();
    let mut lib = Library::new();
    let id = lib.get(&f, "qa/water_beneath.vmf").unwrap();
    let m = lib.materials[id];
    assert_eq!((m.mode, m.frames, m.scroll), (3, 3, [0.4, 0.]));
    assert_eq!(m.surface.detail_params[3], 12.);
    assert_eq!((m.surface.sequence, m.surface.fps), (2, 24.));
    assert!((m.surface.phong[1] - 24. / 255.).abs() < 0.001);
    assert!((m.surface.emission[0] - 240. / 255.).abs() < 0.001);
}

#[test]
fn water_fog_range_side_and_refraction_survive_library_resolution() {
    let get = |shader: &str, args: &str| {
        let src = format!(r#"{shader} {{ "$basetexture" "qa/dot" "$normalmap" "qa/dot" {args} }}"#);
        let f = Files::from([
            ("materials/qa/unit.vmt".into(), src.into_bytes()),
            ("materials/qa/dot.vtf".into(), vtf(&[111], false)),
        ]);
        let mut lib = Library::new();
        let i = lib.get(&f, "qa/unit").unwrap();
        lib.materials[i]
    };
    let fog = r#""$fogenable" "1" "$fogstart" "32" "$fogend" "96" "$abovewater" "0" "$refractamount" ".8""#;
    let m = get("Water", fog);
    assert_eq!(m.mode, 3);
    assert_eq!(&m.surface.phase[2..], &[1. / 64., 1.]);
    assert_eq!(m.surface.reflection[3], 0.8);
    let off = get(
        "Water",
        r#""$fogenable" "0" "$fogend" "256" "$refractamount" "7""#,
    );
    assert_eq!(&off.surface.phase[2..], &[0., 0.]);
    assert_eq!(off.surface.reflection[3], 1.);
    let near = get(
        "Water",
        r#""$fogenable" "1" "$fogstart" "19" "$fogend" "10" "$abovewater" "1""#,
    );
    assert_eq!(&near.surface.phase[2..], &[1., 0.]);
    let defaults = get("Water", "");
    for bad in ["nan", "1e90", "bad"] {
        let src = format!(r#""$refractamount" "{bad}" "$fogend" "{bad}" "$abovewater" "{bad}""#);
        let s = get("Water", &src).surface;
        assert_eq!(s.reflection[3], defaults.surface.reflection[3]);
        assert_eq!(&s.phase[2..], &defaults.surface.phase[2..]);
        assert!(s.phase.iter().all(|v| v.is_finite()));
    }
    let glass = get("Refract", fog);
    let plain = get("Refract", r#""$refractamount" ".8""#);
    assert_eq!(glass.mode, 4);
    assert_eq!(&glass.surface.phase[2..], &plain.surface.phase[2..]);
}

#[test]
fn renderer_abi_matches_gpu_c() {
    use crate::scene::{Atmosphere, Draw, Vertex};
    use std::mem::{offset_of, size_of};

    assert_eq!(size_of::<Vertex>(), 44);
    assert_eq!(offset_of!(Vertex, normal), 40);
    assert_eq!(size_of::<Atmosphere>(), 96);
    assert_eq!(offset_of!(Atmosphere, world_fog), 32);
    assert_eq!(offset_of!(Atmosphere, sky_fog), 64);
    assert_eq!(size_of::<Surface>(), 124);
    assert_eq!(size_of::<Draw>(), 192);
    assert_eq!(offset_of!(Draw, surface.normal2), 68);
    assert_eq!(offset_of!(Draw, surface.sequence), 88);
    assert_eq!(offset_of!(Draw, surface.fps), 92);
    assert_eq!(offset_of!(Draw, surface.params), 96);
    assert_eq!(offset_of!(Draw, surface.phase), 176);
}
