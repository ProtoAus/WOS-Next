// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::play::{demoline::marks::Sort, tas::rec};

fn sample() -> String {
    let mut data =
        "FTESURF-REC 14\nmap surf_test\ntrack 0\nleg 0\nstartseg 0\ntickrate 0.015\nbegin\n"
            .to_owned();
    for i in 0..=40 {
        data.push_str(match i {
            4 => "stage 1 4\n",
            6 => "restart 1 6\n",
            8 => "stagestart 1 8\n",
            32 => "stagepost 1 24 200\nstage 2 32\n",
            36 => "warp 0.535 1 0 0 0 0 0 0\n",
            _ => "",
        });
        let (fl, vz) = match i {
            0..=9 => (5, 0),
            10..=13 => (0, 300),
            14..=18 => (16, -90),
            19..=27 => (0, -100),
            _ => (1, 0),
        };
        let t = i as f64 * 0.015;
        data.push_str(&format!(
            "{t:.3} {i} 0 0 150 200 {vz} 0 0 {fl} 0 0 0 0 0 0 0\n"
        ));
    }
    data.push_str("end 40 41 0 0\n");
    data
}

#[test]
fn ranked_parent_extracts_only_the_matching_stage_and_labels_its_contacts() {
    let data = sample();
    let ranked = Some(rec::Ranked {
        parent: true,
        ms: 360,
    });
    let decode = |text: &str, leg| rec::read(text.as_bytes(), "surf_test", (0, leg), 24, ranked);
    for text in [data.clone(), data.replace("stagepost 1 24 200\n", "")] {
        let trace = Trace::from_samples(decode(&text, 2).unwrap());
        let first = trace.points.first().unwrap();
        let last = trace.points.last().unwrap();
        assert_eq!(
            (first.pos[0], first.tick, last.pos[0], last.tick),
            (8., 0., 32., 24.)
        );
        assert!(first.apart);
        assert_eq!(trace.level, 250. * 250. / 1600.);
        for sort in [Sort::Jump, Sort::Leave, Sort::Land] {
            assert!(
                trace
                    .marks
                    .iter()
                    .any(|m| m.sort == sort && m.speed == 250.),
                "{sort:?}"
            );
        }
    }
    let abandoned = data.split_once("end ").unwrap().0;
    assert!(decode(abandoned, 2).is_ok());
    assert!(decode(abandoned.split_once("stage 2 ").unwrap().0, 2).is_err());
    assert!(
        rec::read(
            abandoned.as_bytes(),
            "surf_test",
            (0, 0),
            40,
            Some(rec::Ranked {
                parent: false,
                ms: 600
            })
        )
        .is_err()
    );
    for leg in [0, 1, 3, 4] {
        assert!(decode(&data, leg).is_err());
    }
    for bad in [
        data.replace("stagepost 1 24", "stagepost 1 25"),
        data.replace("end 40", "end 3"),
        data.replace("track 0", "track 1"),
        data.replace("surf_test", "surf_other"),
        data.replace(" 200 -90 ", " NaN -90 "),
    ] {
        assert!(decode(&bad, 2).is_err());
    }
}

#[test]
fn main_tas_and_stage_replays_are_bounded_and_never_join_warps() {
    let data = sample();
    let ranked = Some(rec::Ranked {
        parent: false,
        ms: 600,
    });
    let main = rec::read(data.as_bytes(), "surf_test", (0, 0), 40, ranked).unwrap();
    let tas = rec::decode(data.as_bytes(), "surf_test", (0, 0), 40).unwrap();
    for b in [main, tas] {
        let trace = Trace::from_samples(b);
        assert!(trace.points.iter().any(|p| p.tick == 36. && p.apart));
        assert!(trace.marks.iter().any(|m| m.boarding.is_some()));
    }
    let stage = data.replace("leg 0\nstartseg 0", "leg 2\nstartseg 1");
    assert!(rec::read(stage.as_bytes(), "surf_test", (0, 2), 40, ranked).is_ok());
    assert!(rec::read(stage.as_bytes(), "surf_test", (0, 0), 40, ranked).is_err());
    let other = data.replace("tickrate 0.015", "tickrate 0.01");
    assert!(rec::read(other.as_bytes(), "surf_test", (0, 0), 40, ranked).is_err());
    let rate = Some(rec::Ranked {
        parent: false,
        ms: 400,
    });
    assert_eq!(
        rec::read(other.as_bytes(), "surf_test", (0, 0), 40, rate)
            .unwrap()
            .lead
            .len(),
        28
    );
}

fn choice(recording: Recording) -> Choice {
    Choice {
        recording,
        leg: (0, 0),
        place: 4,
        player: "Guest".into(),
        map: "surf_test".into(),
    }
}
fn reply(lines: &mut Demolines, i: usize, ok: bool) {
    let which = lines.lines[i].which;
    let (tx, rx) = mpsc::channel();
    lines.download = Some(Download {
        which,
        rx,
        cancelled: false,
    });
    let trace =
        Trace::from_samples(rec::decode(sample().as_bytes(), "surf_test", (0, 0), 40).unwrap());
    assert!(
        tx.send(if ok { Ok(trace) } else { Err("missing".into()) })
            .is_ok()
    );
}

#[test]
fn results_follow_recording_not_place_and_never_revive_hidden_lines() {
    let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    g.times.sample("surf_test", vec![]);
    let ranked = Recording::Ranked {
        id: 42,
        parent: false,
        ticks: 40,
        ms: 600,
    };
    let tas = Recording::Tas { id: 42, ticks: 40 };
    assert!(g.public_demoline(choice(ranked)).is_err(), "offline");
    g.tas.allowed = true;
    g.public_demoline(choice(ranked)).unwrap();
    g.public_demoline(choice(tas)).unwrap();
    assert_eq!(g.demolines.lines.len(), 2);
    reply(&mut g.demolines, 1, true);
    g.public_demoline(choice(ranked)).unwrap();
    assert!(g.demoline_frame([0.; 3], false).is_none());
    let l = &g.demolines.lines[0];
    assert!(l.ready() && l.window().is_some() && !l.marks.is_empty());
    assert_eq!((&*l.name, l.place), ("Guest", 4));
    assert!(g.watch.is_none());
    g.public_demoline(choice(ranked)).unwrap();
    reply(&mut g.demolines, 1, true);
    g.public_demoline(choice(ranked)).unwrap();
    g.public_demoline(choice(ranked)).unwrap();
    assert!(g.demoline_frame([0.; 3], false).is_none());
    assert!(!g.demolines.lines[1].ready());
    reply(&mut g.demolines, 1, false);
    assert!(g.demoline_frame([0.; 3], true).unwrap().contains("missing"));
    assert_eq!(g.demolines.lines.len(), 1);
    for id in 1..MOST {
        g.public_demoline(choice(Recording::Tas { id, ticks: 40 }))
            .unwrap();
    }
    assert!(g.public_demoline(choice(ranked)).is_err());
    reply(&mut g.demolines, 1, true);
    g.demolines.clear();
    assert!(g.demoline_frame([0.; 3], false).is_none() && g.demolines.lines.is_empty());
}

#[cfg(feature = "menu-web")]
#[test]
#[ignore = "read-only live public WOS board and one published recording; no local maps or profile"]
fn live_ranked_demoline() {
    let name = "surf_garden";
    let board = crate::menu_web::board(name, 0, 0, 0, 0).unwrap();
    let r = board
        .rows
        .iter()
        .find_map(|r| r.recording)
        .expect("no public replay");
    let t = r.load(name, (0, 0)).unwrap();
    assert!(t.points.len() > 2 && !t.marks.is_empty());
}

#[cfg(feature = "menu-web")]
#[test]
#[ignore = "read-only public stage with standalone and parent recordings"]
fn live_ranked_stages() {
    let name = "surf_kitsune";
    let board = crate::menu_web::board(name, 0, 2, 0, 0).unwrap();
    for want_parent in [false, true] {
        let r = board
            .rows
            .iter()
            .filter_map(|r| r.recording)
            .find(|r| matches!(r, Recording::Ranked{parent,..} if *parent == want_parent))
            .unwrap();
        let trace = r
            .load(name, (0, 2))
            .unwrap_or_else(|e| panic!("parent={want_parent}: {e}"));
        assert!(trace.points.len() > 2);
        assert_eq!(
            trace.points.last().unwrap().tick as u64,
            (r.seconds() / 0.015).round() as u64
        );
    }
}
