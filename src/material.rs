// SPDX-License-Identifier: GPL-2.0-or-later
pub mod audit;
use crate::pack::*;
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
};
#[link(name = "zstd")]
unsafe extern "C" {
    fn ZSTD_decompress(dst: *mut u8, capacity: usize, src: *const u8, len: usize) -> usize;
}

pub(crate) fn material_path(path: &str, ext: &str) -> String {
    let path = key(path.trim());
    let name = path
        .split('/')
        .filter(|p| !matches!(*p, "" | "."))
        .collect::<Vec<_>>()
        .join("/");
    let name = name.strip_prefix("materials/").unwrap_or(&name);
    let name = name.strip_suffix(ext).unwrap_or(name);
    format!("materials/{name}{ext}")
}

// Tokenize before folding path separators: a quoted \\ or // is not a comment.
fn token<'a>(text: &mut &'a str) -> Option<&'a str> {
    loop {
        *text = text.trim_start();
        if text.starts_with("//") {
            *text = text.split_once('\n')?.1;
        } else if text.starts_with("/*") {
            *text = text.split_once("*/")?.1;
        } else {
            break;
        }
    }
    if let Some(s) = text.strip_prefix('"') {
        let (value, rest) = s.split_once('"')?;
        *text = rest;
        return Some(value);
    }
    let n = match text.as_bytes().first()? {
        b'{' | b'}' => 1,
        b'[' => text.find(']')? + 1,
        _ => text
            .find(|c: char| c.is_whitespace() || matches!(c, '{' | '}' | '"'))
            .unwrap_or(text.len()),
    };
    let (value, rest) = text.split_at(n);
    *text = rest;
    Some(value)
}
// Nested DX9/HDR blocks override top-level values on the PC renderer. Do
// not collect shader parameters from arbitrary proxies or DX8 fallbacks.
fn block_priority(block: &str, shader: &str, hdr: bool) -> Option<u8> {
    if block.is_empty() || matches!(block, "texturescroll" | "animatedtexture") {
        return Some(0);
    }
    if matches!(block, "replace" | "insert") {
        return Some(5);
    }
    let suffix = block
        .strip_prefix(shader)
        .and_then(|s| s.strip_prefix('_'))
        .unwrap_or(block);
    match suffix {
        "hdr_dx9" if hdr => return Some(4),
        "hdr" if hdr => return Some(3),
        "dx9" => return Some(2),
        _ => {}
    }
    let (op, level) = block.split_once("dx")?;
    let n = level.trim_end_matches("_20b").parse::<u16>().ok()?;
    let active = match op {
        ">=" => 98 >= n,
        "<=" => 98 <= n,
        ">" => 98 > n,
        "<" => 98 < n,
        "=" => 98 == n,
        _ => false,
    };
    active.then_some(1)
}
#[derive(Default)]
pub(crate) struct Vmt {
    pub(crate) shader: String,
    proximity: [f32; 4],
    frame: [f32; 4],
    params: BTreeMap<String, String>,
    read: Option<Box<RefCell<BTreeSet<String>>>>,
}
impl Vmt {
    pub(crate) fn parse(data: &[u8], hdr: bool) -> Result<Self> {
        check(data.len() <= 1 << 20, "oversize VMT")?;
        let text = String::from_utf8_lossy(data);
        let mut text = text
            .trim_start_matches('\u{feff}')
            .split('\0')
            .next()
            .unwrap_or_default();
        let shader = key(token(&mut text).ok_or("empty VMT")?);
        check(
            !shader.is_empty() && shader.len() <= 128 && token(&mut text) == Some("{"),
            "VMT header",
        )?;
        let mut out = Self {
            shader,
            ..Self::default()
        };
        let mut blocks: Vec<String> = Vec::new();
        let mut graph = BTreeMap::new();
        let mut args: BTreeMap<String, String> = BTreeMap::new();
        let mut variants: BTreeMap<u8, BTreeMap<String, String>> = BTreeMap::new();
        let mut animation: Option<(u8, BTreeMap<String, String>)> = None;
        while let Some(k) = token(&mut text) {
            if k == "}" {
                let Some(block) = blocks.pop() else { break };
                if let Some(result) = args.remove("resultvar") {
                    graph.insert(result, (block.clone(), std::mem::take(&mut args)));
                }
                args.clear();
                // Demise's tar has separate bump and base AnimatedTexture blocks.
                // Pair each rate with its own target, in either key order, before
                // merging the DX/HDR variants and the enclosing patch chain.
                if block == "animatedtexture"
                    && let Some((priority, mut proxy)) = animation.take()
                {
                    let params = variants.entry(priority).or_default();
                    if matches!(
                        proxy.get("animatedtexturevar").map(String::as_str),
                        Some("$bumpmap" | "$normalmap")
                    ) {
                        if let Some(rate) = proxy.remove("animatedtextureframerate") {
                            params.entry("normal_fps".into()).or_insert(rate);
                        }
                    } else {
                        for (k, v) in proxy {
                            params.entry(k).or_insert(v);
                        }
                    }
                }
                continue;
            }
            if k.starts_with('[') {
                continue;
            }
            check(k.len() <= 256, "VMT key length")?;
            let key_name = key(k);
            let Some(v) = token(&mut text) else { break };
            let colour;
            let v = if v == "{"
                && matches!(
                    key_name.as_str(),
                    "$color"
                        | "$color2"
                        | "$fogcolor"
                        | "srgb?$fogcolor"
                        | "$refracttint"
                        | "$reflecttint"
                ) {
                let (channels, rest) = text.split_once('}').ok_or("VMT colour")?;
                check(channels.len() <= 256, "VMT colour length")?;
                text = rest;
                colour = format!("{{{channels}}}");
                &colour
            } else {
                v
            };
            if v == "{" {
                check(blocks.len() < 32, "VMT nesting")?;
                blocks.push(key_name);
                continue;
            }
            if v == "}" {
                break;
            }
            let block = blocks.last().map_or("", String::as_str);
            if out.shader == "unlittwotexture"
                && blocks.len() == 2
                && blocks[0] == "proxies"
                && matches!(
                    block,
                    "playerproximity" | "subtract" | "clamp" | "gaussiannoise" | "sine" | "add"
                )
            {
                if args.len() < 16 && graph.len() < 48 && v.len() < 256 && key_name.len() < 64 {
                    args.insert(key_name, key(v.trim()));
                }
                continue;
            }
            // Numeric, declarative proxies inherit the enclosing shader variant.
            let priority = if matches!(block, "texturescroll" | "animatedtexture") {
                blocks
                    .iter()
                    .filter(|b| *b != "proxies")
                    .try_fold(0, |p, b| {
                        block_priority(b, &out.shader, hdr).map(|q| p.max(q))
                    })
            } else {
                block_priority(block, &out.shader, hdr)
            };
            let Some(priority) = priority else { continue };
            let k = match key_name.split_once('?') {
                Some(("hdr", k)) if hdr => k,
                Some(("ldr", k)) if !hdr => k,
                Some(("srgb", "$fogcolor")) => key_name.as_str(),
                Some(_) => continue,
                None => key_name.as_str(),
            };
            if !(k.starts_with('$')
                || k == "include"
                || k == "srgb?$fogcolor"
                || k.starts_with("texturescroll")
                || k.starts_with("animatedtexture"))
            {
                continue;
            }
            let params = if block == "animatedtexture" {
                if !matches!(k, "animatedtexturevar" | "animatedtextureframerate") {
                    continue;
                }
                &mut animation
                    .get_or_insert_with(|| (priority, BTreeMap::new()))
                    .1
            } else {
                variants.entry(priority).or_default()
            };
            check(
                v.len() <= 4096 && params.len() < 1024,
                "VMT parameter limit",
            )?;
            params.entry(k.to_owned()).or_insert_with(|| key(v.trim()));
        }
        for layer in variants.into_values() {
            out.params.extend(layer);
        }
        // Reduce only recognised, acyclic proxy shapes to constants. Proxies
        // are data: never run a map script or evaluate arbitrary expressions.
        if !graph.is_empty() {
            let input = |var: &str, op: &str, field: &str| {
                let (kind, params) = graph.get(var)?;
                (kind == op)
                    .then(|| params.get(field).map(String::as_str))
                    .flatten()
            };
            let num = |raw: &str| -> Option<f32> {
                out.params
                    .get(raw)
                    .map_or(raw, String::as_str)
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite())
            };
            let rate = |var: &str| num(input(var, "playerproximity", "scale")?);
            let alpha = input("$alpha", "sine", "sinemin").unwrap_or("$alpha");
            if let Some(fade) = input(alpha, "subtract", "srcvar2").and_then(rate) {
                let base = input(alpha, "subtract", "srcvar1")
                    .and_then(|arg| {
                        if let Some(min) = input(arg, "gaussiannoise", "minval") {
                            Some(0.5 * (num(min)? + num(input(arg, "gaussiannoise", "maxval")?)?))
                        } else {
                            num(arg)
                        }
                    })
                    .unwrap_or(1.);
                let period = input("$alpha", "sine", "sineperiod")
                    .and_then(num)
                    .unwrap_or(0.);
                out.proximity = [
                    base.clamp(0., 1.),
                    fade.clamp(0., 1.),
                    period.clamp(0., 60.),
                    0.,
                ];
            }
            if let Some(source) = input("$frame", "clamp", "srcvar1")
                && let Some(scale) = input(source, "subtract", "srcvar1").and_then(rate)
                && let Some(bias) = input(source, "subtract", "srcvar2").and_then(num)
            {
                out.frame = [
                    scale.clamp(0., 1024.),
                    bias.clamp(-65536., 65536.),
                    input("$frame", "clamp", "min")
                        .and_then(num)
                        .unwrap_or(0.)
                        .clamp(0., 511.),
                    input("$frame", "clamp", "max")
                        .and_then(num)
                        .unwrap_or(511.)
                        .clamp(0., 511.),
                ];
            }
        }
        Ok(out)
    }
    fn param(&self, k: &str) -> Option<&str> {
        let value = self.params.get(k)?;
        if let Some(read) = &self.read {
            read.borrow_mut().insert(k.to_owned());
        }
        (!value.is_empty()).then_some(value.as_str())
    }
    pub(crate) fn value(&self, k: &str, default: f32) -> f32 {
        self.param(k)
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|x| x.is_finite())
            .unwrap_or(default)
    }
    fn flag(&self, k: &str) -> bool {
        self.value(k, 0.) != 0. || self.param(k) == Some("true")
    }
    pub(crate) fn texture(&self, k: &str) -> Option<String> {
        let name = self.param(k)?;
        if name.starts_with("_rt_") || matches!(name, "env_cubemap" | "$whiteimage") {
            return None;
        }
        Some(material_path(name, ".vtf"))
    }
    pub(crate) fn diffuse(&self) -> impl Iterator<Item = (String, bool)> + '_ {
        ["$hdrbasetexture", "$hdrcompressedtexture", "$basetexture"]
            .into_iter()
            .filter_map(|k| self.texture(k).map(|file| (file, k != "$basetexture")))
    }
    pub(crate) fn second(&self) -> Option<String> {
        if self.shader == "worldvertextransition" {
            self.texture("$basetexture2")
        } else if self.shader == "unlittwotexture" {
            self.texture("$texture2")
        } else {
            None
        }
    }
    pub(crate) fn sky_cube(&self) -> Option<String> {
        self.texture("$envmap")
    }
    pub(crate) fn bottom(&self) -> Option<String> {
        self.param("$bottommaterial")
            .map(|name| material_path(name, ".vmt"))
    }
    fn normal_fps(&self) -> f32 {
        self.value("normal_fps", 0.).clamp(0., 240.)
    }
    pub(crate) fn normal(&self) -> Option<String> {
        self.texture("$normalmap")
            .or_else(|| self.texture("$bumpmap"))
    }
    fn colour(&self, k: &str, default: [f32; 3]) -> [f32; 3] {
        self.colour_signed(k, default).map(|x| x.max(0.))
    }
    fn colour_signed(&self, k: &str, default: [f32; 3]) -> [f32; 3] {
        let Some(s) = self.param(k) else {
            return default;
        };
        let factor = if s.starts_with('{') { 1. / 255. } else { 1. };
        let mut parts = s
            .trim_matches(['[', ']', '{', '}'])
            .split_whitespace()
            .filter_map(|x| x.parse::<f32>().ok())
            .filter(|x| x.is_finite())
            .map(|x| (x * factor).clamp(-64., 64.));
        let Some(r) = parts.next() else {
            return default;
        };
        [r, parts.next().unwrap_or(r), parts.next().unwrap_or(r)]
    }
    fn tint(&self) -> [f32; 4] {
        let mut out = [1.; 4];
        if let Some(color) = self.param("$color2").or_else(|| self.param("$color")) {
            let scale = if color.starts_with('{') {
                1. / 255.
            } else {
                1.
            };
            let mut channels = color.trim_matches(['[', ']', '{', '}']).split_whitespace();
            for channel in &mut out[..3] {
                if let Some(c) = channels
                    .next()
                    .and_then(|s| s.parse::<f32>().ok())
                    .filter(|c| c.is_finite())
                {
                    *channel = (c * scale).clamp(0., 64.)
                }
            }
        }
        out[3] = self.value("$alpha", 1.).clamp(0., 1.);
        out
    }
    fn scroll(&self) -> [f32; 2] {
        let target = self
            .param("texturescrollvar")
            .unwrap_or("$basetexturetransform");
        let bump = matches!(
            self.shader.as_str(),
            "water" | "water_dx90" | "refract" | "refract_dx90"
        );
        if (bump && target != "$bumptransform")
            || (!bump
                && !target.contains("basetexture")
                && !(self.shader == "unlittwotexture" && target == "$texture2transform"))
        {
            return [0.; 2];
        }
        let rate = self.value("texturescrollrate", 0.).clamp(-1024., 1024.);
        let angle = self.value("texturescrollangle", 0.).to_radians();
        [rate * angle.cos(), rate * angle.sin()]
    }
}
// Source uses both <sky>rt and <sky>_rt. Prefer the requested VMT, but
// a repack may ship only the other dynamic range, or only the textures.
fn sky_stems(file: &str) -> Vec<String> {
    let Some(stem) = file
        .strip_suffix(".vmt")
        .filter(|s| s.starts_with("materials/skybox/"))
    else {
        return vec![];
    };
    let Some((base, face)) = stem.split_at_checked(stem.len() - 2) else {
        return vec![];
    };
    if !matches!(face, "rt" | "lf" | "up" | "dn" | "ft" | "bk") {
        return vec![];
    }
    let base = base.trim_end_matches('_');
    let alt = base
        .strip_suffix("_hdr")
        .map_or_else(|| format!("{base}_hdr"), String::from);
    vec![
        format!("{base}{face}"),
        format!("{base}_{face}"),
        format!("{alt}{face}"),
        format!("{alt}_{face}"),
    ]
}
pub(crate) fn sky_textures(file: &str) -> impl Iterator<Item = (String, bool)> {
    let mut stems = sky_stems(file);
    stems.sort_by_key(|s| !s.contains("_hdr"));
    stems
        .into_iter()
        .map(|s| (format!("{s}.vtf"), s.contains("_hdr")))
}
// Both dependency discovery and rendering must evaluate the same patch chain.
pub(crate) fn read_vmt(
    path: &str,
    mut load: impl FnMut(&str) -> Result<Option<Vmt>>,
) -> Result<Vmt> {
    let root = material_path(path, ".vmt");
    let mut file = root.clone();
    let mut layers = vec![];
    let mut seen = vec![];
    while layers.len() < 16 {
        if seen.contains(&file) {
            break;
        }
        seen.push(file.clone());
        let mut script = load(&file)?;
        if layers.is_empty() && script.is_none() {
            let stems = sky_stems(&file);
            for stem in &stems {
                let alt = format!("{stem}.vmt");
                if alt != file {
                    script = load(&alt)?;
                }
                if script.is_some() {
                    break;
                }
            }
            if script.is_none() && !stems.is_empty() {
                // Caller must still find a corresponding VTF.
                return Ok(Vmt {
                    shader: "sky".into(),
                    ..Vmt::default()
                });
            }
        }
        let mut script = script.ok_or_else(|| format!("missing {file}"))?;
        if script.shader != "patch" {
            for layer in layers.into_iter().rev() {
                script.params.extend(layer);
            }
            // A few sky scripts disagree about their face. Prefer the LDR
            // key only if it names this side and the HDR key names another.
            if root.starts_with("materials/skybox/") {
                let face = |name: &str| {
                    let stem = name.trim_end_matches(".vtf").trim_end_matches(".vmt");
                    ["rt", "lf", "up", "dn", "ft", "bk"]
                        .into_iter()
                        .find(|s| stem.ends_with(s))
                };
                if let Some(side) = face(&root)
                    && script.param("$basetexture").and_then(face) == Some(side)
                {
                    for k in ["$hdrbasetexture", "$hdrcompressedtexture"] {
                        if script.param(k).and_then(face).is_some_and(|s| s != side) {
                            script.params.remove(k);
                        }
                    }
                }
            }
            return Ok(script);
        }
        file = material_path(
            script.param("include").ok_or("patch without include")?,
            ".vmt",
        );
        layers.push(script.params);
    }
    Err(format!("cyclic or very deep patch {path}").into())
}

pub struct Texture {
    pub w: u32,
    pub h: u32,
    pub fmt: u32,
    pub levels: Vec<Vec<u8>>,
}
// (GPU format, source bytes per pixel or per 4x4 block). Everything
// except BC textures is converted to the renderer's RGBA8 on the CPU.
fn vtf_layout(fmt: usize) -> Result<(u32, usize)> {
    Ok(match fmt {
        0 | 1 | 11 | 12 | 16 | 23 | 26 => (0, 4),
        2 | 3 | 9 | 10 => (0, 3),
        4 | 6 | 17 | 18 | 19 | 21 | 22 => (0, 2),
        5 | 8 => (0, 1),
        24 | 25 => (0, 8),
        13 | 20 => (13, 8),
        14 | 15 | 70 => (fmt as u32, 16),
        _ => return Err(format!("unhandled VTF format {fmt}").into()),
    })
}
fn vtf_bytes((gpu, stride): (u32, usize), x: usize, y: usize) -> usize {
    if gpu == 0 {
        x * y * stride
    } else {
        x.div_ceil(4) * y.div_ceil(4) * stride
    }
}
impl Texture {
    pub fn rgba(w: u32, h: u32, bytes: Vec<u8>) -> Self {
        Self {
            w,
            h,
            fmt: 0,
            levels: vec![bytes],
        }
    }
    fn vtf(
        d: &[u8],
        rgbs: bool,
        animated: bool,
        budget: usize,
        cube: Option<usize>,
    ) -> Result<Vec<Self>> {
        check(d.span(0, 4)? == b"VTF\0" && d.u(4)? == 7, "unsupported VTF")?;
        let (w, h, fmt, frames, mips) = (
            d.h(16)?,
            d.h(18)?,
            d.u(52)?,
            d.h(24)?,
            d.span(56, 1)?[0] as usize,
        );
        check(
            w > 0
                && h > 0
                && w <= 8192
                && h <= 8192
                && (1..=1024).contains(&frames)
                && mips >= 1
                && mips <= w.max(h).ilog2() as usize + 1,
            "VTF dimensions",
        )?;
        let minor = d.u(8)?;
        let is_cube = d.u(20)? & 0x4000 != 0;
        check(
            is_cube == cube.is_some() && (minor < 2 || d.h(63)? <= 1),
            "unexpected VTF layout",
        )?;
        let faces = if !is_cube {
            1
        } else if minor < 5 && d.h(26)? != 65535 {
            7
        } else {
            6
        };
        if is_cube {
            check(frames == 1 && w == h, "animated or nonsquare environment")?;
        }
        let header = d.u(12)?;
        check(minor <= 6 && (63..=d.len()).contains(&header), "VTF header")?;
        let mut image = None;
        let mut aux = None;
        if minor >= 3 {
            let count = d.u(68)?;
            check(
                count <= 64 && 80 + 8 * count <= d.len(),
                "VTF resource count",
            )?;
            for j in 0..count {
                let p = 80 + 8 * j;
                match d.u(p)? & 0xffffff {
                    0x30 => image = Some(d.u(p + 4)?),
                    0x435841 => {
                        let pos = d.u(p + 4)?;
                        let n = d.u(pos)?;
                        d.span(pos + 4, n)?;
                        check(
                            n == 4 + 4 * mips * frames && d.h(pos + 6)? == 93,
                            "unsupported VTF AXC layout or method",
                        )?;
                        aux = Some(pos + 8);
                    }
                    _ => {}
                }
            }
        }
        let mut ptr = if let Some(offset) = image {
            check(offset >= header, "VTF image in header")?;
            offset
        } else {
            let thumb = d.span(61, 2)?;
            let (x, y) = (thumb[0] as usize, thumb[1] as usize);
            header
                + if x * y == 0 {
                    0
                } else {
                    vtf_bytes(vtf_layout(d.u(57)?)?, x, y)
                }
        };
        let (gpu, stride) = vtf_layout(fmt)?;
        check(!is_cube || aux.is_none(), "AXC cube not supported")?;
        // Some older VTF writers padded sub-block DXT thumbnails differently.
        // For pre-resource files only, a complete mip tail identifies the
        // image start even when that thumbnail's declared size is too large.
        if minor <= 2 && image.is_none() {
            let total: usize = (0..mips)
                .map(|i| {
                    vtf_bytes((gpu, stride), (w >> i).max(1), (h >> i).max(1)) * frames * faces
                })
                .sum();
            if total + ptr > d.len() && total + header <= d.len() {
                ptr = d.len() - total;
            }
        }
        let keep = if animated { frames } else { 1 };
        let mut out: Vec<_> = (0..keep)
            .map(|_| Self {
                w: w as u32,
                h: h as u32,
                fmt: gpu,
                levels: vec![],
            })
            .collect();
        let mut total = 0;
        for level in (0..mips).rev() {
            let (x, y) = ((w >> level).max(1), (h >> level).max(1));
            let bytes = vtf_bytes((gpu, stride), x, y);
            total += if gpu != 0 {
                bytes * keep
            } else {
                x * y * 4 * keep
            };
            check(
                total <= budget.min(256 << 20) && bytes <= 192 << 20,
                "texture allocation limit",
            )?;
            for frame in 0..frames {
                let n = if let Some(p) = aux {
                    aux = Some(p + 4);
                    d.u(p)?
                } else {
                    bytes
                };
                let src = d.span(ptr + cube.unwrap_or(0) * n, n)?;
                ptr += n * faces;
                let Some(tex) = out.get_mut(frame) else {
                    continue;
                };
                let raw = if aux.is_some() {
                    check(bytes <= n * 32768, "VTF AXC size")?;
                    let mut buf = vec![0; bytes];
                    check(
                        unsafe { ZSTD_decompress(buf.as_mut_ptr(), bytes, src.as_ptr(), n) }
                            == bytes,
                        "VTF AXC",
                    )?;
                    Cow::Owned(buf)
                } else {
                    Cow::Borrowed(src)
                };
                if gpu == 0 && fmt != 0 {
                    let mut rgba = Vec::with_capacity(x * y * 4);
                    for c in raw.chunks_exact(stride) {
                        rgba.extend_from_slice(&pixel(c, fmt, rgbs));
                    }
                    tex.levels.push(rgba);
                } else {
                    tex.levels.push(raw.into_owned());
                }
            }
        }
        for tex in &mut out {
            tex.levels.reverse()
        }
        Ok(out)
    }
}
fn srgb(f: f32) -> u8 {
    let v = if f <= 0.0031308 {
        f * 12.92
    } else {
        1.055 * f.powf(1. / 2.4) - 0.055
    };
    (v * 255. + 0.5) as u8
}
fn half(v: u16) -> f32 {
    let exponent = (v >> 10) & 31;
    let fraction = v & 1023;
    if v & 0x8000 != 0 || exponent == 31 {
        return 0.;
    }
    if exponent == 0 {
        return fraction as f32 / 16777216.;
    }
    f32::from_bits(((exponent as u32 + 112) << 23) | ((fraction as u32) << 13))
}
fn pixel(c: &[u8], fmt: usize, rgbs: bool) -> [u8; 4] {
    let word = |i: usize| u16::from_le_bytes([c[i * 2], c[i * 2 + 1]]);
    match fmt {
        1 => [c[3], c[2], c[1], c[0]],
        9 if c == [0, 0, 255] => [0; 4],
        10 if c == [255, 0, 0] => [0; 4],
        2 | 9 => [c[0], c[1], c[2], 255],
        3 | 10 | 16 => [c[2], c[1], c[0], 255],
        5 => [c[0], c[0], c[0], 255],
        6 => [c[0], c[0], c[0], c[1]],
        8 => [255, 255, 255, c[0]],
        11 => [c[1], c[2], c[3], c[0]],
        12 if rgbs => {
            let channel = |i: usize| srgb(c[i] as f32 * c[3] as f32 * (8. / 65025.));
            [channel(2), channel(1), channel(0), 255]
        }
        12 => [c[2], c[1], c[0], c[3]],
        4 | 17 | 18 | 19 | 21 => {
            let v = word(0) as u32;
            let bits =
                |shift: u32, mask: u32| ((((v >> shift) & mask) * 255 + mask / 2) / mask) as u8;
            match fmt {
                4 => [bits(0, 31), bits(5, 63), bits(11, 31), 255],
                17 => [bits(11, 31), bits(5, 63), bits(0, 31), 255],
                19 => [bits(8, 15), bits(4, 15), bits(0, 15), bits(12, 15)],
                _ => [
                    bits(10, 31),
                    bits(5, 31),
                    bits(0, 31),
                    if fmt == 18 { 255 } else { bits(15, 1) },
                ],
            }
        }
        22 => [c[0] ^ 128, c[1] ^ 128, 255, 255],
        24 => [
            srgb(half(word(0))),
            srgb(half(word(1))),
            srgb(half(word(2))),
            (half(word(3)) * 255.) as u8,
        ],
        25 => [c[1], c[3], c[5], c[7]],
        _ => [c[0], c[1], c[2], c[3]],
    }
}

mod surface;
#[cfg(test)]
mod tests;
pub use surface::{CUBE, Surface};
#[derive(Clone, Copy)]
pub struct Material {
    pub diffuse: u32,
    pub normal: u32,
    pub frames: u32,
    pub mode: u32,
    pub alpha: bool,
    pub point: bool,
    pub second: u32,
    pub tint: [f32; 4],
    pub cutoff: f32,
    pub scroll: [f32; 2],
    pub surface: Surface,
    pub additive: bool,
}
impl Default for Material {
    fn default() -> Self {
        Self {
            diffuse: 0,
            normal: 1,
            frames: 1,
            mode: 0,
            alpha: false,
            point: false,
            second: 0,
            tint: [1.; 4],
            cutoff: 0.,
            scroll: [0.; 2],
            surface: Surface::default(),
            additive: false,
        }
    }
}
#[derive(Default)]
pub struct Library {
    pub textures: Vec<Texture>,
    pub materials: Vec<Material>,
    lookup: BTreeMap<String, usize>,
    audit: Option<Box<audit::Report>>,
    images: BTreeMap<(String, bool, bool), (u32, u32)>,
    bytes: usize,
    pub(crate) probes: BTreeMap<String, u32>,
}
impl Library {
    pub fn new() -> Self {
        let mut l = Self::default();
        l.textures.push(Texture::rgba(1, 1, vec![255; 4]));
        l.textures
            .push(Texture::rgba(1, 1, vec![128, 128, 255, 255]));
        // Unused samplerCube bindings still need a texture of the correct type.
        l.textures.push(Texture {
            w: 1,
            h: 1,
            fmt: CUBE,
            levels: vec![vec![0; 4]; 6],
        });
        l
    }
    fn image(
        &mut self,
        files: &Files,
        file: String,
        rgbs: bool,
        animated: bool,
    ) -> Result<(u32, u32)> {
        let data = files
            .get(&file)
            .filter(|d| !d.is_empty())
            .ok_or_else(|| format!("missing {file}"))?;
        let frames = data.h(24).map_err(|e| format!("{file}: {e}"))?;
        let anim = animated && frames > 1;
        let k = (file, rgbs, anim);
        if let Some(id) = self.images.get(&k) {
            return Ok(*id);
        }
        let count = if anim { frames } else { 1 };
        // Leave room for the scene fallback, lighting pages and UI font.
        check(
            self.textures.len() + count <= 8192 - 4,
            "GPU texture table full",
        )?;
        let imgs = Texture::vtf(data, rgbs, anim, (1024 << 20) - self.bytes, None)
            .map_err(|e| format!("{}: {e}", k.0))?;
        if !animated && frames > 1 {
            eprintln!("{}: using first frame of animated texture", k.0);
        }
        self.bytes += imgs
            .iter()
            .flat_map(|t| &t.levels)
            .map(Vec::len)
            .sum::<usize>();
        let entry = (self.textures.len() as u32, imgs.len() as u32);
        self.textures.extend(imgs);
        self.images.insert(k, entry);
        Ok(entry)
    }
    pub(crate) fn particle_image(&mut self, files: &Files, path: &str) -> Result<u32> {
        if files.contains_key(&material_path(path, ".vmt")) {
            let id = self.get(files, path)?;
            Ok(self.materials[id].diffuse)
        } else {
            Ok(self
                .image(files, material_path(path, ".vtf"), false, false)?
                .0)
        }
    }
    fn sequence_image(
        &mut self,
        files: &Files,
        path: String,
        rgbs: bool,
        fps: f32,
    ) -> Result<(u32, u32)> {
        if fps > 0.
            && files
                .get(&path)
                .and_then(|d| d.h(24).ok())
                .is_some_and(|n| (2..=512).contains(&n))
        {
            match self.image(files, path.clone(), rgbs, true) {
                Ok(sequence) => return Ok(sequence),
                Err(e) => eprintln!("{e}, trying frame zero"),
            }
        }
        self.image(files, path, rgbs, false)
    }
    pub fn get(&mut self, files: &Files, path: &str) -> Result<usize> {
        if path.len() > 1024 {
            if let Some(report) = &mut self.audit {
                report.failed("<oversized material name>");
            }
            return Err("material name too long".into());
        }
        let mut name = material_path(path, ".vmt");
        if !files.contains_key(&name)
            && let Some(parent) = files.get(&format!("@bottom/{name}"))
        {
            name = std::str::from_utf8(parent)
                .inspect_err(|_| {
                    if let Some(report) = &mut self.audit {
                        report.failed(&name);
                    }
                })?
                .to_owned();
        }
        if let Some(&id) = self.lookup.get(&name) {
            return Ok(id);
        }
        let result = self.compile(files, &name);
        match &result {
            Ok(id) => {
                self.lookup.insert(name, *id);
            }
            Err(_) => {
                if let Some(report) = &mut self.audit {
                    report.failed(&name);
                }
            }
        }
        result
    }
    fn compile(&mut self, files: &Files, name: &str) -> Result<usize> {
        let mut v = read_vmt(name, |file| {
            files
                .get(file)
                .map(|data| Vmt::parse(data, files.contains_key("@hdr")))
                .transpose()
        })
        .map_err(|e| format!("{name}: {e}"))?;
        if self.audit.is_some() {
            v.read = Some(Box::default());
        }
        let mut fallback = false;
        let mode = if name.starts_with("materials/skybox/") {
            6
        } else {
            match v.shader.as_str() {
                "lightmappedgeneric" | "lightmapped_4wayblend" | "lightmappedreflective" => 0,
                "unlitgeneric" | "unlittwotexture" | "sprite" | "spritecard" | "decalmodulate" => 1,
                "vertexlitgeneric" | "teeth" | "eyes" => 2,
                "water" | "water_dx90" => 3,
                "refract" | "refract_dx90" => 4,
                "sky" | "sky_hdr_dx9" => 6,
                "worldvertextransition" => 7,
                "windowimposter" => 9,
                shader => {
                    fallback = true;
                    eprintln!("{name}: unsupported shader {shader}, approximating");
                    if v.flag("$model") { 2 } else { 0 }
                }
            }
        };
        let flipbook = v.frame[0] > 0. && v.texture("$basetexture") == v.second();
        let mut diffuse = 0;
        let mut sequence = 1;
        let fps = if v.param("animatedtexturevar") == Some("$basetexture") {
            v.value("animatedtextureframerate", 10.).clamp(0., 240.)
        } else {
            0.
        };
        let mut error = None;
        for (path, rgbs) in v.diffuse() {
            match self.sequence_image(files, path, rgbs, if flipbook { 1. } else { fps }) {
                Ok((id, count)) => {
                    sequence = count;
                    if let Some(e) = error.take() {
                        eprintln!("{name}: {e}, using alternate diffuse")
                    }
                    diffuse = id;
                    break;
                }
                Err(e) => error = Some(e),
            }
        }
        if mode == 6
            && diffuse == 0
            && let Some(file) = v.sky_cube()
            && let Some(data) = files.get(&file)
        {
            // Valve face order right, left, back, front, up, down.
            if let Some(face) = crate::maps::SKY
                .iter()
                .position(|k| name.trim_end_matches(".vmt").ends_with(k))
            {
                let mut textures =
                    Texture::vtf(data, false, false, (1024 << 20) - self.bytes, Some(face))?;
                let tex = textures.pop().ok_or("empty cubemap face")?;
                self.bytes += tex.levels.iter().map(Vec::len).sum::<usize>();
                diffuse = self.textures.len() as u32;
                self.textures.push(tex);
                error = None;
            }
        }
        if mode == 6 && diffuse == 0 {
            for (path, rgbs) in sky_textures(name) {
                if !files.get(&path).is_some_and(|d| !d.is_empty()) {
                    continue;
                }
                match self.image(files, path.clone(), rgbs, false) {
                    Ok((id, _)) => {
                        eprintln!("{name}: using sky texture fallback {path}");
                        diffuse = id;
                        error = None;
                        break;
                    }
                    Err(e) => error = Some(e),
                }
            }
        }
        if let Some(e) = error {
            return Err(format!("{name}: {e}").into());
        }
        if mode == 6 && diffuse == 0 {
            return Err(format!("missing sky material or diffuse for {name}").into());
        }
        if v.flag("$emissiveblendenabled") && v.flag("$additive") {
            // These materials name three pictures of their own instead of the
            // diffuse map. Use the existing second and detail bindings.
            let mut channel = |key| -> Result<u32> {
                let file = v.texture(key).ok_or("missing emissive channel")?;
                Ok(self.image(files, file, false, false)?.0)
            };
            let shape = channel("$emissiveblendbasetexture")?;
            let flow = channel("$emissiveblendflowtexture")?;
            let glow = channel("$emissiveblendtexture")?;
            let intensity = v.value("$emissiveblendstrength", 1.).clamp(0., 64.);
            let [u, w, _] = v.colour_signed("$emissiveblendscrollvector", [0.; 3]);
            let [r, g, b] = v
                .colour("$emissiveblendtint", [1.; 3])
                .map(|x| x * intensity);
            let id = self.materials.len();
            self.materials.push(Material {
                mode: 13,
                diffuse: shape,
                second: flow,
                scroll: [u, w],
                tint: [r, g, b, 1.],
                alpha: true,
                additive: true,
                surface: Surface {
                    detail: glow,
                    params: [1024., 0., 0., 0.],
                    ..Default::default()
                },
                ..Default::default()
            });
            if let Some(report) = &mut self.audit {
                report.record(&v, fallback);
            }
            return Ok(id);
        }
        if diffuse == 0
            && v.sky_cube().is_none()
            && !matches!(mode, 3 | 4)
            && v.param("$color").is_none()
            && v.param("$color2").is_none()
        {
            eprintln!("{name}: no diffuse texture specified, using white");
        }
        let mut second = if mode == 7 {
            if let Some(path) = v.second() {
                self.image(files, path, false, false)?.0
            } else {
                eprintln!("{name}: no transition texture, using base");
                diffuse
            }
        } else {
            0
        };
        let (normal, frames) = if let Some(path) = v.normal() {
            self.sequence_image(files, path, false, v.normal_fps())
                .unwrap_or_else(|e| {
                    eprintln!("{name}: {e}, using flat normal");
                    (1, 1)
                })
        } else {
            (1, 1)
        };
        let mut tint = v.tint();
        let mut surface = self.surface(files, &v, mode, normal, sequence, fps);
        let mut mode = mode;
        if v.shader == "unlittwotexture"
            && let Some(file) = v.second()
        {
            let layer = if flipbook {
                Some(diffuse)
            } else {
                self.image(files, file, false, false).ok().map(|x| x.0)
            };
            if let Some(id) = layer {
                mode = 14;
                second = id;
                surface.phase = v.proximity;
                surface.emission = if flipbook { v.frame } else { [0.; 4] };
                surface.phase[3] =
                    f32::from(v.param("texturescrollvar") == Some("$texture2transform"));
            }
        }
        // A pure envmap (e.g. a glowing ramp edge) has no white base layer.
        if mode == 1 && diffuse == 0 && surface.probe != 0 && v.texture("$basetexture").is_none() {
            tint[..3].fill(0.);
        }
        // Sprite VMTs can request additive blending without $additive.
        // Honour the same render modes as the WOS map-particle bake.
        let additive = v.flag("$additive")
            || (v.shader == "sprite"
                && matches!(v.param("$spriterendermode"), Some("3" | "5" | "7" | "9")));
        let id = self.materials.len();
        self.materials.push(Material {
            diffuse,
            normal,
            frames,
            mode,
            second,
            tint,
            alpha: matches!(mode, 3 | 4)
                || (mode != 6 && (v.flag("$translucent") || additive || tint[3] < 1.)),
            point: v.flag("$pointsamplemagfilter"),
            cutoff: if v.flag("$alphatest") {
                v.value("$alphatestreference", 0.5).clamp(0., 1.)
            } else {
                0.
            },
            scroll: v.scroll(),
            surface,
            additive,
        });
        if let Some(report) = &mut self.audit {
            report.record(&v, fallback);
        }
        Ok(id)
    }
}
