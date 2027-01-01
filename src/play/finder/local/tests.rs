// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use wosnext::labfeed::Phase;

#[test]
fn guide_bound_to_level_and_routes() {
    let key = |bsp, zone| {
        LocalFiles {
            bsp: [bsp; 32],
            zone,
        }
        .token()
    };
    assert_ne!(key(42, None), key(42, Some([0; 32])));
    assert_ne!(key(42, None), key(40, None));
    let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    assert_eq!(select(&g, "main").unwrap(), Target::Main);
    for bad in ["", "0", "1", "b1", "b+1", "stage 2"] {
        assert!(select(&g, bad).is_err());
    }
    g.course = Some(crate::course::display_tests::fixture());
    assert_eq!(select(&g, "1").unwrap(), Target::Stage(1));
    assert!(select(&g, "01").is_err());
    assert!(select(&g, "b1000").is_err());
}

/// Report each installed local level independently. Include every route in
/// launch-only mode; leave full solve and exact preview replay for named trials.
#[test]
#[ignore = "private local maps; run under the game lock from a disposable checkout"]
fn installed() -> Result<()> {
    use std::io::Write;
    let mut maps = maps::catalog()?
        .into_iter()
        .map(|(name, _)| name)
        .collect::<Vec<_>>();
    if let Ok(cases) = std::env::var("WOS_GUIDE_CASES") {
        maps.retain(|id| cases.split(',').any(|case| case == id));
    }
    let audit = std::env::var_os("WOS_GUIDE_AUDIT").is_some();
    let mut errors = 0;
    let mut launched = 0;
    for name in maps {
        let key = name.to_ascii_lowercase();
        if maps::compat::course(&key)
            && !maps::compat::local_revision(&paths::course_maps(&key), &key)
        {
            println!("NATIVE {name}");
            continue;
        }
        let mut game = match open(&name) {
            Ok(game) => game,
            Err(e) => {
                println!("LOAD {name} {e}");
                errors += 1;
                continue;
            }
        };
        let legs = game.course.as_ref().map_or(vec![(0, 0)], Course::legs);
        let kind = if game.course.is_some() {
            "timed"
        } else {
            "free"
        };
        for (track, stage) in legs {
            let target = match (track, stage) {
                (0, 0) => Target::Main,
                (0, n) => Target::Stage(n),
                (n, _) => Target::Bonus(n),
            };
            let token = target.token();
            if !audit && token != std::env::var("WOS_GUIDE_ROUTE").unwrap_or_else(|_| "main".into())
            {
                continue;
            }
            launched += 1;
            let mut last = None;
            assert_eq!(select(&game, &token)?, target);
            let result = search::solve(&mut game, target, |b| {
                b.validate()?;
                last = Some((b.phase, b.lead.len(), b.steps));
                if audit {
                    return Err("audit: launch ok".into());
                }
                Ok(())
            });
            if audit && last.is_some() {
                println!("START {kind} {name} {token}");
            } else if let Err(e) = result {
                println!("ERROR {kind} {name} {token} {e}");
                errors += 1;
            } else {
                let (phase, len, steps) = last.unwrap();
                assert!(matches!(phase, Phase::Verified | Phase::Partial));
                println!("{phase:?} {kind} {name} {token} {len} {steps}");
            }
            std::io::stdout().flush()?;
        }
    }
    assert!(launched > 0, "no matching local routes");
    assert_eq!(errors, 0);
    Ok(())
}
