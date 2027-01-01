// SPDX-License-Identifier: GPL-2.0-or-later
//! A bounded JSON document for untrusted zone files. Check ignored metadata
//! too, and reject duplicate keys rather than choosing between two layouts.
use crate::{Result, check};
use std::collections::BTreeMap;

pub(super) enum Json {
    Object(BTreeMap<String, Json>),
    Array(Vec<Json>),
    String(String),
    Number(f64),
    Bool(bool),
    Null,
}

pub(super) fn parse(text: &str) -> Result<Json> {
    let mut reader = Reader { text, left: 32768 };
    let value = reader.value(0)?;
    reader.space();
    check(reader.text.is_empty(), "trailing zone JSON")?;
    Ok(value)
}

struct Reader<'a> {
    text: &'a str,
    left: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        self.text = self.text.trim_start_matches([' ', '\t', '\r', '\n']);
    }

    fn take(&mut self, token: &str) -> bool {
        if let Some(rest) = self.text.strip_prefix(token) {
            self.text = rest;
            true
        } else {
            false
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json> {
        check(depth <= 24 && self.left > 0, "zone JSON too complex")?;
        self.left -= 1;
        self.space();
        if self.take("{") {
            let mut fields = BTreeMap::new();
            self.space();
            if !self.take("}") {
                loop {
                    self.space();
                    let key = self.string()?;
                    self.space();
                    check(self.take(":"), "expected zone JSON colon")?;
                    let old = fields.insert(key, self.value(depth + 1)?);
                    check(old.is_none(), "duplicate zone JSON key")?;
                    self.space();
                    if self.take("}") {
                        break;
                    }
                    check(self.take(","), "expected zone JSON comma")?;
                }
            }
            Ok(Json::Object(fields))
        } else if self.take("[") {
            let mut items = Vec::new();
            self.space();
            if !self.take("]") {
                loop {
                    items.push(self.value(depth + 1)?);
                    self.space();
                    if self.take("]") {
                        break;
                    }
                    check(self.take(","), "expected zone JSON comma")?;
                }
            }
            Ok(Json::Array(items))
        } else if self.text.starts_with('"') {
            Ok(Json::String(self.string()?))
        } else if self.take("true") {
            Ok(Json::Bool(true))
        } else if self.take("false") {
            Ok(Json::Bool(false))
        } else if self.take("null") {
            Ok(Json::Null)
        } else {
            self.number()
        }
    }

    fn digits(&mut self) -> Result<()> {
        let before = self.text.len();
        self.text = self.text.trim_start_matches(|c: char| c.is_ascii_digit());
        check(before != self.text.len(), "expected zone JSON digit")
    }

    fn number(&mut self) -> Result<Json> {
        let start = self.text;
        self.take("-");
        if !self.take("0") {
            self.digits()?;
        }
        if self.take(".") {
            self.digits()?;
        }
        if self.take("e") || self.take("E") {
            if !self.take("-") {
                self.take("+");
            }
            self.digits()?;
        }
        let len = start.len() - self.text.len();
        check(len <= 64, "zone number too long")?;
        let n = start[..len].parse::<f64>()?;
        check(n.is_finite(), "non-finite zone number")?;
        Ok(Json::Number(n))
    }

    fn next(&mut self) -> Result<char> {
        let c = self.text.chars().next().ok_or("truncated zone string")?;
        self.text = &self.text[c.len_utf8()..];
        Ok(c)
    }

    fn code_unit(&mut self) -> Result<u32> {
        let mut code = 0;
        for _ in 0..4 {
            code = code * 16 + self.next()?.to_digit(16).ok_or("bad zone Unicode escape")?;
        }
        Ok(code)
    }

    fn string(&mut self) -> Result<String> {
        check(self.take("\""), "expected zone JSON string")?;
        let mut out = String::new();
        loop {
            out.push(match self.next()? {
                '"' => return Ok(out),
                '\\' => match self.next()? {
                    c @ ('"' | '\\' | '/') => c,
                    'b' => '\x08',
                    'f' => '\x0c',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    'u' => {
                        let mut code = self.code_unit()?;
                        if (0xd800..=0xdbff).contains(&code) {
                            check(self.take("\\u"), "missing low surrogate")?;
                            let low = self.code_unit()?;
                            check((0xdc00..=0xdfff).contains(&low), "bad low surrogate")?;
                            code = 0x10000 + (code - 0xd800) * 1024 + low - 0xdc00;
                        }
                        char::from_u32(code).ok_or("bad zone Unicode scalar")?
                    }
                    _ => return Err("bad zone JSON escape".into()),
                },
                '\0'..='\x1f' => return Err("unescaped control in zone string".into()),
                c => c,
            });
        }
    }
}
