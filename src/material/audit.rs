// SPDX-License-Identifier: GPL-2.0-or-later
//! Offline diagnostic, not a renderer parity claim. Count resolved materials
//! once, not once per face. Only active HDR/patch variants reach this point.
//! A queried parameter may still be approximated, clamped, or unsupported on
//! the GPU. Unqueried parameters include defaults, metadata and inactive flags.
use super::{Library, Vmt};
use crate::{maps, pack::Result, scene::Scene};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

#[derive(Default)]
pub(super) struct Report {
    shaders: BTreeMap<String, usize>,
    approximated: BTreeMap<String, usize>,
    queried: BTreeMap<String, usize>,
    unqueried: BTreeMap<String, usize>,
    failed: BTreeSet<String>,
}

impl Report {
    pub(super) fn record(&mut self, script: &Vmt, fallback: bool) {
        *self.shaders.entry(script.shader.clone()).or_default() += 1;
        if fallback {
            *self.approximated.entry(script.shader.clone()).or_default() += 1;
        }
        let read = script.read.as_ref().unwrap().borrow();
        for key in script.params.keys() {
            // `include` controls patch resolution, not the resulting shader.
            if key == "include" {
                continue;
            }
            let counts = if read.contains(key) {
                &mut self.queried
            } else {
                &mut self.unqueried
            };
            *counts.entry(key.clone()).or_default() += 1;
        }
    }
    pub(super) fn failed(&mut self, name: &str) {
        self.failed.insert(name.to_owned());
    }
}

// Material keys and shader names come from a BSP, not from command-line
// literals. Emit valid JSON even for control characters in a quoted VMT.
fn quoted(out: &mut String, value: &str) {
    out.push('"');
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c if c.is_control() => write!(out, "\\u{:04x}", c as u32).unwrap(),
            _ => out.push(c),
        }
    }
    out.push('"');
}

fn counts(out: &mut String, key: &str, entries: &BTreeMap<String, usize>) {
    write!(out, ",\"{key}\":{{").unwrap();
    for (i, (name, count)) in entries.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        quoted(out, name);
        write!(out, ":{count}").unwrap();
    }
    out.push('}');
}

fn inspect(id: &str) -> Result<String> {
    let files = maps::open(id)?;
    let mut library = Library::new();
    library.audit = Some(Box::default());
    let scene = Scene::with_library(&files, library)?;
    let report = scene.lib.audit.as_deref().unwrap();
    let mut out = format!(
        "{{\"map\":\"{id}\",\"hdr\":{},\"resolved\":{},\"missing\":{},\"skipped_props\":{}",
        files.contains_key("@hdr"),
        scene.lib.lookup.len(),
        scene.missing.len(),
        scene.skipped_props
    );
    counts(&mut out, "shaders", &report.shaders);
    counts(&mut out, "fallback_shaders", &report.approximated);
    counts(&mut out, "queried", &report.queried);
    counts(&mut out, "unqueried", &report.unqueried);
    out.push_str(",\"failed_materials\":[");
    for (i, name) in report.failed.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        quoted(&mut out, name);
    }
    out.push_str("]}");
    Ok(out)
}

pub fn survey(prefix: &str) -> Result<()> {
    let mut found = false;
    let mut failed = 0;
    for (id, _) in maps::catalog()? {
        if !id.starts_with(prefix) {
            continue;
        }
        found = true;
        match inspect(&id) {
            Ok(line) => println!("{line}"),
            Err(err) => {
                failed += 1;
                eprintln!("{id}: {err}");
                println!("{{\"map\":\"{id}\",\"error\":\"inspection-failed\"}}");
            }
        }
    }
    if !found {
        return Err("no matching map in local catalogue".into());
    }
    if failed != 0 {
        return Err(format!("{failed} material inspections failed").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
