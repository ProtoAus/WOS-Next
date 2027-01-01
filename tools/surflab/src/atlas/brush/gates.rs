// SPDX-License-Identifier: GPL-2.0-or-later
//! A next-stage spawn can be in a different room. Aim for a brush that sends
//! the player there, not the spawn itself. Never use this as a finish test.
use super::{field, row};
use wosnext::V;

pub(crate) struct Gate {
    pub target: String,
    pub centre: V,
    pub extent: V,
}

fn gate(fields: &[(&str, &str)], models: &[u8]) -> Option<Gate> {
    let get = |key| fields.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
    if get("classname")? != "trigger_teleport" {
        return None;
    }
    let index = get("model")?.strip_prefix('*')?.parse().ok()?;
    if index == 0 {
        return None;
    }
    let model = row(models, index, 48).ok()?;
    let mut xyz = get("origin").unwrap_or("0 0 0").split_ascii_whitespace();
    let mut centre = [0.; 3];
    let mut extent = [0.; 3];
    for (i, x) in centre.iter_mut().enumerate() {
        let origin = xyz.next()?.parse::<f64>().ok()?;
        let lo = field(model, 4 * i).ok()?;
        let hi = field(model, 12 + 4 * i).ok()?;
        *x = (origin + (lo + hi) * 0.5) as f32;
        extent[i] = (hi - lo) as f32;
        if !x.is_finite() || lo > hi || !extent[i].is_finite() {
            return None;
        }
    }
    Some(Gate {
        target: get("target")?.to_owned(),
        centre,
        extent,
    })
}

// Like pack::entities, split only at whole-line braces. Do not interpret any
// entity outputs. The unmodified native loader handles the actual triggers.
pub(super) fn extract(data: &[u8], models: &[u8]) -> Vec<Gate> {
    let text = String::from_utf8_lossy(data);
    let mut gates = Vec::new();
    let mut fields = Vec::new();
    for line in text.lines() {
        match line.trim().trim_end_matches('\0') {
            "{" => fields.clear(),
            "}" => {
                if let Some(g) = gate(&fields, models) {
                    gates.push(g);
                }
            }
            line => {
                if let Some((key, value)) = line.strip_prefix('"').and_then(|s| s.split_once('"'))
                    && matches!(key, "classname" | "target" | "model" | "origin")
                    && let Some(v) = value
                        .trim()
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                {
                    fields.push((key, v));
                }
            }
        }
    }
    gates
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translated_model_bounds_and_missing_model() {
        let text = br#"{
"classname" "trigger_teleport"
"target" "next"
"origin" "5 9 10"
"model" "*1"
"OnStartTouch" "}"
}"#;
        let mut models = [0u8; 96];
        models[60..64].copy_from_slice(&4f32.to_le_bytes());
        assert!(extract(text, &models[..48]).is_empty());
        let gates = extract(text, &models);
        assert_eq!(gates.len(), 1);
        assert_eq!(gates[0].target, "next");
        assert_eq!(gates[0].centre, [7., 9., 10.]);
    }
}
