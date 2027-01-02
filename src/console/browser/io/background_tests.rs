// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

fn public(name: &str) -> Map {
    Map {
        public: true,
        photo: Some(name.into()),
        ..Map::new(name)
    }
}
#[test]
fn reveal_follows_the_displayed_map_and_stops_at_full_opacity() {
    let mut b = Browser::new(false);
    b.replace_maps(vec![public("surf_a"), public("surf_b")]);
    b.go(1);
    let now = Instant::now();
    b.io.photo = Some(Photo {
        id: "surf_a".into(),
        aspect: 1.5,
        ready: now,
    });
    let revision = b.revision;
    for (ms, alpha) in [(0, 0.), (160, 0.5), (320, 1.), (2000, 1.)] {
        let (actual, aspect) = b.photo(now + Duration::from_millis(ms)).unwrap();
        assert!((actual - alpha).abs() < 1e-5);
        assert_eq!(aspect, 1.5);
    }
    assert_eq!(revision, b.revision);
    b.select(1);
    assert!(b.photo(now).is_none());
    assert!(matches!(b.photo_job(),Some(Command::Photo(id)) if id=="surf_b"));
    b.io.failed_photo = Some("surf_b".into());
    assert!(b.photo_job().is_none());
    b.select(0);
    assert_eq!(b.photo(now + Duration::from_secs(2)), Some((1., 1.5)));
    b.go(4);
    assert!(b.background().is_none() && b.photo_job().is_none());
}
#[test]
fn missions_use_their_own_map_and_private_maps_never_request_art() {
    let mut b = Browser::new(false);
    b.replace_maps(vec![
        Map::new("surf_a_private"),
        public("surf_demise"),
        public("surf_garden"),
    ]);
    b.go(1);
    assert!(b.photo_job().is_none());
    super::super::story::tests::published(&mut b);
    b.go(super::super::story::STORY);
    assert!(matches!(b.photo_job(),Some(Command::Photo(id)) if id=="surf_demise"));
    b.go(super::super::story::EVENTS);
    b.mission_action(super::super::story::Action::Level(1), 1);
    assert_eq!(b.photo_id(), Some("surf_garden"));
    b.go(5);
    assert!(b.photo_job().is_none());
}
#[cfg(feature = "menu-web")]
#[test]
fn only_explicit_aliases_fall_back_to_parent_art() {
    let mut b = Browser::new(true);
    let mut entries = ["surf_a", "surf_a_css", "surf_a_fix", "surf_port"]
        .into_iter()
        .map(|id| {
            (
                id.to_owned(),
                Map {
                    public: true,
                    ..Map::new(id)
                },
            )
        })
        .collect();
    catalogue::editions(
        &mut entries,
        &[("surf_port".into(), "surf_a".into())].into(),
    );
    b.replace_maps(entries.into_values().collect());
    b.io.online_art = Some(
        [
            ("surf_a".into(), "main".into()),
            ("surf_a_css".into(), "css".into()),
        ]
        .into(),
    );
    b.go(1);
    for photo in [Some("main"), Some("css"), None, Some("main")] {
        assert_eq!(b.photo_id(), photo);
        b.choose_build(true);
    }
}
#[cfg(feature = "menu-web")]
#[test]
#[ignore = "opt-in public photo index and one actual background JPEG"]
fn portable_photo_and_coverage() {
    let index = crate::menu_web::photo_index().unwrap();
    let data = crate::menu_web::catalogue().unwrap();
    let mut b = Browser::new(true);
    b.replace_maps(catalogue::load(Some(&data)).unwrap());
    b.go(1);
    b.io.online_art = Some(index);
    let mut covered = 0;
    let mut ids = std::collections::BTreeSet::new();
    let mut count = 0;
    for m in b.maps.iter().filter(|m| m.public) {
        count += 1;
        let index = b.io.online_art.as_ref().unwrap();
        if let Some(id) = m
            .photo
            .as_ref()
            .or_else(|| index.get(&m.id))
            .or_else(|| m.art_parent().and_then(|id| index.get(id)))
        {
            covered += 1;
            ids.insert(id);
        }
    }
    eprintln!(
        "catalogue: {covered}/{count} linked, {} distinct photos",
        ids.len()
    );
    let i = b
        .visible
        .iter()
        .position(|&i| b.maps[i].id == "surf_anubis")
        .unwrap();
    b.select(i);
    let (w, h, bytes) = crate::menu_web::photo(b.photo_id().unwrap()).unwrap();
    eprintln!("Anubis background: {w}x{h}");
    assert_eq!(bytes.len(), (w * h * 4) as usize);
    assert!(w >= 1280 && h >= 720);
}
