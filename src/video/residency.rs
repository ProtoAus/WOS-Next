// SPDX-License-Identifier: GPL-2.0-or-later
//! SDL handles never cross threads. Only the immutable source mip bytes do.
use super::*;
use crate::loading;
use cache::Key;

pub(super) struct Image(*mut c_void);
impl Drop for Image {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { gpu_release(self.0) }
        }
    }
}
impl Image {
    fn create(tex: &Texture, bytes: usize) -> Result<Rc<Self>> {
        let faces = if tex.fmt & crate::material::CUBE != 0 {
            6
        } else {
            1
        };
        let n = tex.levels.len();
        check(
            n.is_multiple_of(faces) && (1..=32).contains(&(n / faces)),
            "bad mip chain",
        )?;
        let levels: Vec<_> = tex
            .levels
            .iter()
            .map(|m| Shader {
                data: m.as_ptr(),
                len: m.len(),
            })
            .collect();
        let mut image = Self(std::ptr::null_mut());
        check(
            unsafe {
                gpu_texture(
                    &mut image.0,
                    tex.w,
                    tex.h,
                    tex.fmt,
                    (n / faces) as u32,
                    levels.as_ptr(),
                    bytes.try_into()?,
                )
            } != 0,
            "texture upload failed",
        )?;
        Ok(Rc::new(image))
    }
}

// Drop before releasing any newly referenced images, even on early return.
struct Pending;
impl Drop for Pending {
    fn drop(&mut self) {
        unsafe { gpu_abort() }
    }
}
impl Video {
    pub fn replace(&mut self, scene: &mut Scene) -> Result<()> {
        self.upload(scene, None)
    }
    pub(super) fn upload(
        &mut self,
        scene: &mut Scene,
        initial_font: Option<Texture>,
    ) -> Result<()> {
        let start = std::time::Instant::now();
        let (workers, profile) = loading::config();
        // The picker needs valid buffers even with no visible geometry.
        let [opaque, blended] = scene.index_capacity().map(|n| u32::try_from(n.max(1) * 4));
        let mirrored = u32::try_from(scene.mirror_capacity() * 4);
        scene.opaque_dirty = true;
        scene.forget_mirror();
        let textures = &mut scene.lib.textures;
        check(textures.len() < 8192, "too many texture bindings")?;
        let mut keys = vec![None; textures.len()];
        // Level-specific lightmaps are large and would displace shared assets.
        let atlas = scene.atlas as usize;
        let ldr_page = textures[atlas].fmt == LDR_PAGE;
        let limit = self.cache.limit;
        if limit != 0 {
            loading::batches(
                workers.min(keys.len()),
                keys.iter_mut().enumerate(),
                |(i, k)| {
                    let t = &textures[i];
                    if !(atlas..=atlas + 1).contains(&i)
                        && t.levels.iter().map(Vec::len).sum::<usize>() <= limit
                    {
                        *k = Some(Key::of(t));
                    }
                    Ok(())
                },
            )?;
        }
        let hashed = start.elapsed();
        let mut images = Vec::with_capacity(textures.len() + 1);
        let mut admissions = Vec::new();
        let mut hits = 0;
        let mut saved = 0;
        let mut uploaded = 0;
        let pending = Pending;
        check(
            unsafe { gpu_stage(size(&scene.vertices), opaque?, blended?, mirrored?) } != 0,
            "vertex/index staging failed",
        )?;
        if !scene.lights.lamps.is_empty() {
            let (lights, crowd) = (&mut scene.lights, &mut scene.crowd);
            let level = Level {
                places: crowd.places.as_ptr(),
                indices: crowd.indices.as_ptr(),
                grid: lights.grid.as_ptr(),
                lists: lights.lists.as_ptr(),
                lamps: lights.lamps.as_ptr(),
                places_size: size(&crowd.places),
                indices_size: size(&crowd.indices),
                grid_size: size(&lights.grid),
                lists_size: size(&lights.lists),
                lamps_size: size(&lights.lamps),
                picks_size: (crowd.capacity() * size_of::<u32>()) as u32,
            };
            check(unsafe { gpu_live(&level) } != 0, "real-time lamps failed")?;
            crowd.fresh = !crowd.picks.is_empty();
            // Only the card reads these.
            (crowd.indices, lights.grid, lights.lists) = Default::default();
            lights.changed = 0..0;
            crowd.changed = 0..0;
            scene.glows.changed = 0..0;
        }
        for (tex, key) in textures.drain(..).zip(keys) {
            let bytes = tex.levels.iter().map(Vec::len).sum::<usize>();
            if let Some(image) = key.as_ref().and_then(|k| self.cache.get(k)) {
                hits += 1;
                saved += bytes;
                images.push(image);
            } else {
                let image = Image::create(&tex, bytes)?;
                if let Some(k) = key {
                    admissions.push((k, images.len(), bytes));
                }
                uploaded += bytes;
                images.push(image);
            }
        }
        let font = images.len() as u32;
        images.push(match initial_font {
            Some(tex) => Image::create(&tex, tex.levels[0].len())?,
            None => self.active[self.font as usize].clone(),
        });
        let bindings: Vec<_> = images.iter().map(|t| t.0).collect();
        check(
            unsafe {
                gpu_ready(
                    scene.vertices.as_ptr(),
                    bindings.as_ptr(),
                    bindings.len() as u32,
                )
            } != 0,
            "level upload failed",
        )?;
        drop(pending);
        // Only a successful submit may publish handles to the next load.
        for (key, i, bytes) in admissions {
            self.cache.insert(key, images[i].clone(), bytes);
        }
        self.active = images;
        self.ldr_page = ldr_page;
        self.font = font;
        self.dirty = true;
        scene.vertices = vec![];
        if profile {
            eprintln!(
                "load_texture_cache hits={hits} saved_bytes={saved} upload_bytes={uploaded} entries={} retained_bytes={} hash_ms={:.3} total_ms={:.3}",
                self.cache.len(),
                self.cache.used,
                hashed.as_secs_f64() * 1000.,
                start.elapsed().as_secs_f64() * 1000.
            );
        }
        Ok(())
    }
}
