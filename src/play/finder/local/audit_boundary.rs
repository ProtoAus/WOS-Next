// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use std::fs;
use wosnext::commands::Route;

#[test]
fn stage_boundary_must_agree_with_route_checker() -> Result<()> {
    let root = std::env::temp_dir().join(format!("wos-surf-audit-{}", std::process::id()));
    fs::create_dir(&root)?;
    fs::create_dir_all(root.join("zones/local"))?;
    let zone = root.join("zones/local/synthetic.json");
    fs::write(
        &zone,
        r#"{"formatVersion":1,"tracks":{"main":{"zones":{"segments":[
        {"checkpoints":[{"regions":[{"bottom":-10,"height":120,"teleDestTargetname":"start","points":[[-20,-32],[20,-32],[20,32],[-20,32]]}]}]},
        {"checkpoints":[{"regions":[{"bottom":-10,"height":120,"teleDestTargetname":"next","points":[[180,-32],[220,-32],[220,32],[180,32]]}]}]}],
        "end":{"regions":[{"bottom":-10,"height":120,"points":[[380,-32],[420,-32],[420,32],[380,32]]}]}}}}}"#,
    )?;
    let mut g = Game::new("", Some(([0.; 3], [0.; 3])))?;
    g.course = Some(Course::load_local(&root, "synthetic")?);
    fs::remove_file(zone)?;
    fs::remove_dir(root.join("zones/local"))?;
    fs::remove_dir(root.join("zones"))?;
    fs::remove_dir(root)?;
    let at = |x, y| Player {
        pos: [x, y, 0.],
        ..Player::default()
    };
    let mut results = vec![];
    for (stage, start, stop) in [(1, 0., 200.), (2, 200., 400.), (1, 0., 400.)] {
        let c = g.course.as_mut().unwrap();
        c.reset();
        assert!(c.arm(0, stage));
        let plan = Plan {
            leg: (0, stage),
            start: [start, 0., 0.],
            launch: [1., 0., 0.],
            goals: c.guide_targets(0),
            timed: true,
            settles: false,
            one_hop: false,
        };
        let mut zero = None;
        let mut prev = at(start, 0.);
        for (tick, next) in [at(start, 100.), at(stop, 100.), at(stop, 0.)]
            .into_iter()
            .enumerate()
        {
            let c = g.course.as_mut().unwrap();
            c.tick(&prev, &next, 0.015);
            if tick < 2 {
                assert!(c.attempt().running());
                assert!(plan.clock(&g, tick, &mut zero));
            } else {
                let route = Route::stage(stage as u32)?
                    .finished(true, c)
                    .unwrap_or(false);
                let local = c.finished() && plan.clock(&g, tick, &mut zero);
                results.push((stage, stop, route, local));
            }
            prev = next;
        }
    }
    assert_eq!(
        results,
        [
            (1, 200., true, true),
            (2, 400., true, true),
            (1, 400., false, false)
        ]
    );
    Ok(())
}
