// SPDX-License-Identifier: GPL-2.0-or-later
//! Bounded binary DMX reader for embedded PCF libraries. References are indices,
//! never external GUID lookups. Walk *all* attributes, including unused ones:
//! misreading one tag can otherwise turn the next attribute into plausible data.
use crate::pack::{Bytes, Result, check};
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

enum Value<'a> {
    Links(Vec<usize>),
    Text(&'a str),
    Number(f32),
    Vector([f32; 4]),
    Other,
}
#[derive(Default)]
pub(super) struct Element<'a> {
    pub(super) kind: &'a str,
    pub(super) name: &'a str,
    fields: BTreeMap<&'a str, Value<'a>>,
}
impl Element<'_> {
    pub(super) fn text(&self, key: &str) -> &str {
        match self.fields.get(key) {
            Some(Value::Text(s)) => s,
            _ => "",
        }
    }
    pub(super) fn ids(&self, key: &str) -> &[usize] {
        match self.fields.get(key) {
            Some(Value::Links(v)) => v,
            _ => &[],
        }
    }
    pub(super) fn num(&self, key: &str, default: f32) -> f32 {
        match self.fields.get(key) {
            Some(Value::Number(v)) => *v,
            _ => default,
        }
    }
    pub(super) fn vector(&self, key: &str, default: [f32; 4]) -> [f32; 4] {
        match self.fields.get(key) {
            Some(Value::Vector(v)) => *v,
            _ => default,
        }
    }
}
struct Reader<'a> {
    tail: &'a [u8],
    version: u8,
    strings: Vec<&'a str>,
    elements: usize,
    budget: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (head, tail) = self.tail.split_at_checked(n).ok_or("truncated PCF")?;
        self.tail = tail;
        Ok(head)
    }
    fn count(&mut self, limit: usize) -> Result<usize> {
        let n = self.take(4)?.u(0)?;
        check(n <= limit, "PCF count limit")?;
        Ok(n)
    }
    fn string(&mut self) -> Result<&'a str> {
        let s = self.tail[..self.tail.len().min(1025)].z(0)?;
        self.take(s.len() + 1)?;
        Ok(s)
    }
    fn symbol(&mut self) -> Result<&'a str> {
        let id = if self.version == 5 {
            self.take(4)?.u(0)?
        } else {
            self.take(2)?.h(0)?
        };
        self.strings
            .get(id)
            .copied()
            .ok_or_else(|| "bad PCF string index".into())
    }
    fn value(&mut self) -> Result<Value<'a>> {
        let tag = self.take(1)?[0];
        check((1..=28).contains(&tag), "unknown PCF type")?;
        let array = tag > 14;
        let ty = if array { tag - 14 } else { tag };
        let count = if array { self.count(16384)? } else { 1 };
        self.budget = self
            .budget
            .checked_sub(1 + count)
            .ok_or("PCF attribute budget")?;
        if ty == 1 {
            let mut links = Vec::new();
            for _ in 0..count {
                let id = self.take(4)?.i(0)?;
                if id != -1 {
                    check(
                        (id as usize) < self.elements,
                        "invalid or external PCF link",
                    )?;
                    links.push(id as usize);
                }
            }
            return Ok(Value::Links(links));
        }
        let mut value = Value::Other;
        for _ in 0..count {
            value = match ty {
                2 => Value::Number(self.take(4)?.i(0)? as f32),
                3 => Value::Number(self.take(4)?.f(0)?),
                4 => Value::Number(self.take(1)?[0] as f32),
                5 => Value::Text(if self.version >= 4 && !array {
                    self.symbol()?
                } else {
                    self.string()?
                }),
                6 => {
                    let size = self.count(1 << 20)?;
                    self.take(size)?;
                    Value::Other
                }
                7 => Value::Number(self.take(4)?.i(0)? as f32 / 10000.),
                8 => {
                    let c: [u8; 4] = self.take(4)?.try_into()?;
                    Value::Vector(c.map(f32::from))
                }
                9..=14 => {
                    let mut v = [0.; 4];
                    let n = [2, 3, 4, 3, 4, 16][(ty - 9) as usize];
                    for i in 0..n {
                        let x = self.take(4)?.f(0)?;
                        if let Some(out) = v.get_mut(i) {
                            *out = x;
                        }
                    }
                    Value::Vector(v)
                }
                _ => unreachable!(),
            };
        }
        Ok(if array { Value::Other } else { value })
    }
}
pub(super) fn parse(data: &[u8]) -> Result<Vec<Element<'_>>> {
    check(data.len() <= 4 << 20, "PCF byte limit")?;
    let header = data[..data.len().min(128)].z(0)?;
    let parts: Vec<_> = header.split_ascii_whitespace().collect();
    let [
        "<!--",
        "dmx",
        "encoding",
        "binary",
        v,
        "format",
        "pcf",
        _,
        "-->",
    ] = parts.as_slice()
    else {
        return Err("expected binary PCF".into());
    };
    let version = v.parse::<u8>()?;
    check((2..=5).contains(&version), "unsupported DMX version")?;
    let mut r = Reader {
        tail: &data[header.len() + 1..],
        version,
        strings: vec![],
        elements: 0,
        budget: 262144,
    };
    let n = if version >= 4 {
        r.count(65536)?
    } else {
        r.take(2)?.h(0)?
    };
    for _ in 0..n {
        let s = r.string()?;
        r.strings.push(s);
    }
    r.elements = r.count(16384)?;
    let mut out = Vec::new();
    for _ in 0..r.elements {
        let kind = r.symbol()?;
        let name = if version >= 4 {
            r.symbol()?
        } else {
            r.string()?
        };
        r.take(16)?; // GUID
        out.push(Element {
            kind,
            name,
            ..Default::default()
        });
    }
    for e in &mut out {
        for _ in 0..r.count(512)? {
            let key = r.symbol()?;
            check(
                e.fields.insert(key, r.value()?).is_none(),
                "duplicate PCF attribute",
            )?;
        }
    }
    check(r.tail.is_empty(), "trailing PCF data")?;
    Ok(out)
}
