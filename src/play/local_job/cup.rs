// SPDX-License-Identifier: GPL-2.0-or-later
//! Live judge: one operator-owned world. Fixed-size intent in, a trusted state
//! sample out. A client cannot supply a clock, origin, checkpoint or physics.
use super::*;
use crate::play::Cmd;
use std::io::{Read, Write};
use wosnext::commands::Input;

pub(crate) fn world(root: &Path, name: &str) -> Result<([u8; 32], Game)> {
    // The operator's own folder. It may link to maps kept elsewhere, so that a
    // map update reaches tournaments too.
    let file = root.join(format!("{name}.bsp")).canonicalize()?;
    if !maps::compat::course(name) || maps::compat::local_revision(root, name) {
        let (build, g) = open_file(root, name, &file, Surf::read)?;
        return Ok((build.bsp, g));
    }
    let mut bsp = [0; 32];
    let (files, bytes) = maps::read_bsp(name, &file, true, false, Some(&mut bsp))?;
    let mut g = Game::spawn(Spawn::prepare(bytes, None)?);
    let c = Course::load(root, name)?;
    g.points = maps::viewpoints(&files)?;
    c.validate_targets(&g.points)?;
    g.cmd.maxvelocity = c.max_velocity();
    g.course = Some(c);
    g.place(0, 1, false)?;
    Ok((bsp, g))
}
fn input(frame: [u8; 24]) -> Result<(Input, u8)> {
    let f = |i: usize| f32::from_le_bytes(frame[i * 4..i * 4 + 4].try_into().unwrap());
    let b = frame[20];
    check(
        b < 8 && frame[21] <= 2 && frame[22..] == [0, 0],
        "invalid controls",
    )?;
    let cmd = Cmd {
        forward: f(0),
        side: f(1),
        up: f(2),
        jump: i32::from(b & 1),
        duck: i32::from((b >> 1) & 1),
        walk: i32::from((b >> 2) & 1),
        ..Cmd::native_defaults()
    };
    Ok((Input::capture([f(3), f(4)], &cmd)?, frame[21]))
}
fn sample(c: &Course) -> [u8; 11] {
    let mut out = [0; 11];
    let a = c.attempt();
    if a.leg().0 != 0 || a.single() || a.kinds()[0] != crate::course::Kind::Clean {
        return out;
    }
    let elapsed = (a.clock().unwrap_or_default() * 1_000_000.).round() as u64;
    out[0] = if a.over() {
        2
    } else if a.running() {
        1
    } else {
        0
    };
    out[1..9].copy_from_slice(&elapsed.to_le_bytes());
    let d = c.display(0.);
    let progress = if d.stages > 1 {
        1000 * d.stage.saturating_sub(1) / d.stages
    } else if d.gates_total > 0 {
        1000 * d.gates / (d.gates_total + 1)
    } else {
        1001
    };
    out[9..].copy_from_slice(&(progress as u16).to_le_bytes());
    out
}
pub(super) fn serve(root: &Path, name: &str) -> Result<()> {
    let (hash, mut g) = world(root, name)?;
    // One process per racer: give back what only loading needed.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        unsafe { malloc_trim(0) };
    }
    let mut rx = std::io::stdin().lock();
    let mut tx = std::io::stdout().lock();
    tx.write_all(b"JDG1")?;
    tx.write_all(&hash)?;
    tx.flush()?;
    let mut frame = [0; 24];
    while rx.read_exact(&mut frame).is_ok() {
        let (command, restart) = input(frame)?;
        match restart {
            1 => g.restart(),
            2 => g.place(0, 1, false)?,
            _ => {}
        }
        let mut cmd = g.cmd;
        command.apply(&mut g.player, &mut cmd);
        g.step(cmd);
        tx.write_all(&sample(g.course.as_ref().unwrap()))?;
        tx.flush()?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_score_fields_or_nonfinite_axes() {
        let mut bytes = [0; 24];
        assert!(input(bytes).is_ok());
        bytes[23] = 1;
        assert!(input(bytes).is_err());
        bytes[23] = 0;
        bytes[..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(input(bytes).is_err());
    }
}
