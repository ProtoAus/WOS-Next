// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{material::Texture, pack::*, scene::*};
mod cache;
mod residency;
use residency::Image;
use std::{
    ffi::{CString, c_char, c_void},
    rc::Rc,
    time::Duration,
};
#[repr(C)]
struct Shader {
    data: *const u8,
    len: usize,
}
#[repr(C)]
struct Frame {
    view: [[f32; 4]; 5],
    time: f32,
    wire: i32,
    bright: i32,
    specular: i32,
    vsync: i32,
    atmosphere: crate::scene::Atmosphere,
    draw: *const Draw,
    count: u32,
    atlas: u32,
    font: u32,
    blur: i32,
    queue: i32,
    ldr_page: i32,
    opaque_count: u32,
    opaque_dirty: u32,
    mirror: Mirror,
    rooms: *const crate::scene::Room,
    room_count: u32,
    paths: *const crate::scene::Path,
    herds: *const crowd::Herd,
    picks: *const u32,
    lamps: *const lights::Lamp,
    places: *const crowd::Place,
    moved: *const Vertex,
    herd_count: u32,
    picks_size: u32,
    lamps_at: u32,
    lamps_size: u32,
    places_at: u32,
    places_size: u32,
    moved_at: u32,
    moved_size: u32,
    behind: Behind,
    riders: *const crate::rider::Instance,
    palettes: *const crate::rider::gear::Palette,
    rider_count: u32,
    detailed: u32,
    equipped: u32,
    marks: u32,
    fitting: i32,
    light_tiles: lights::Tiles,
}
/// The changed part of a list, and where it starts and how long it is, in bytes.
fn part<T>(list: &[T], range: &std::ops::Range<usize>) -> (*const T, u32, u32) {
    let changed = &list[range.clone()];
    (
        changed.as_ptr(),
        (range.start * size_of::<T>()) as u32,
        size(changed),
    )
}
/// What maps with real-time lamps keep on the card. Sizes are in bytes.
#[repr(C)]
struct Level {
    places: *const crowd::Place,
    indices: *const u32,
    grid: *const u32,
    lists: *const u32,
    lamps: *const lights::Lamp,
    places_size: u32,
    indices_size: u32,
    grid_size: u32,
    lists_size: u32,
    lamps_size: u32,
    picks_size: u32,
}
pub const ATLAS_W: u32 = 2048;
pub const ATLAS_H: u32 = 4096;
// 12–38 Roboto, 14–28 Google Sans Medium, 16–120 Bebas Neue digits, with letters at 16, 32 and 48.
pub const GLYPHS: usize = 96 * (27 + 15 + 105);
#[repr(C)]
#[derive(Default, Copy, Clone)]
pub struct Glyph {
    pub u: f32,
    pub v: f32,
    pub w: f32,
    pub h: f32,
    pub x: f32,
    pub y: f32,
    pub advance: f32,
}
#[repr(C)]
pub struct Event {
    pub kind: i32,
    pub key: i32,
    pub ctrl: i32,
    pub clicks: i32,
    pub x: f32,
    pub y: f32,
    pub dx: f32,
    pub dy: f32,
    text: [u8; 64],
    pub timestamp: u64,
    pub device: u32,
}
const _: () = assert!(std::mem::size_of::<Event>() == 112);
impl Event {
    /// What a controller presses for the player: a key by name, or the mouse.
    pub fn new(kind: i32, key: &str) -> Self {
        Self::sample(0, kind, key)
    }
    pub fn sample(timestamp: u64, kind: i32, key: &str) -> Self {
        let mut event: Self = unsafe { std::mem::zeroed() };
        event.timestamp = timestamp;
        event.kind = kind;
        event.text[..key.len()].copy_from_slice(key.as_bytes());
        event
    }
    pub fn name(&self) -> String {
        String::from_utf8_lossy(self.text.split(|&x| x == 0).next().unwrap()).into_owned()
    }
}
pub type Quad = [f32; 16];
unsafe extern "C" {
    fn gpu_open(
        codes: *const Shader,
        validation: i32,
        aa: i32,
        vsync: i32,
        raw: i32,
        asset: *const u8,
        asset_size: u32,
        warm_riders: i32,
        equipment: *const crate::rider::gear::Vertex,
        equipment_bytes: u32,
    ) -> i32;
    fn gpu_stage(vb: u32, ib: u32, blended: u32, mirrored: u32) -> i32;
    fn gpu_live(level: *const Level) -> i32;
    fn gpu_abort();
    fn gpu_release(image: *mut c_void);
    fn gpu_texture(
        out: *mut *mut c_void,
        w: u32,
        h: u32,
        fmt: u32,
        n: u32,
        levels: *const Shader,
        size: u32,
    ) -> i32;
    fn gpu_ready(v: *const Vertex, bindings: *const *mut c_void, count: u32) -> i32;
    fn gpu_render(
        f: *const Frame,
        idx: *const u32,
        isize: u32,
        fx: *const Vertex,
        fsize: u32,
        ui: *const Quad,
        usize: u32,
        shot: *const c_char,
        rgb4k: *mut u8,
        metrics: *mut crate::telemetry::Driver,
    ) -> i32;
    fn gpu_menu_frame(
        font: u32,
        vsync: i32,
        queue: i32,
        ui: *const Quad,
        bytes: u32,
        metrics: *mut crate::telemetry::Driver,
        preview: *const crate::rider::Instance,
        palettes: *const crate::rider::gear::Palette,
        equipped: u32,
        marks: u32,
    ) -> i32;
    fn gpu_copy(text: *const c_char) -> i32;
    fn gpu_paste(out: *mut u8, n: i32) -> i32;
    fn gpu_cursor(edge: i32);
    fn gpu_pointer(show: i32);
    fn gpu_steam() -> i32;
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    fn gpu_browse(url: *const c_char) -> i32;
    fn gpu_keyboard(show: i32, x: f32, y: f32, w: f32, h: f32) -> i32;
    fn gpu_close();
    fn gpu_fonts(
        g: *mut Glyph,
        count: u32,
        map: *mut u8,
        width: u32,
        height: u32,
        fonts: *const Shader,
    ) -> i32;
    fn gpu_canvas(size: *mut u32);
    fn gpu_photo_begin();
    fn gpu_photo_enter();
    fn gpu_photo_leave();
    fn gpu_photo_canvas() -> i32;
    fn photo_save(pixels: *mut u8, path: *const c_char, preview: *const c_char) -> i32;
    fn photo_thumbnail(path: *const c_char) -> i32;
    fn photo_pointer(x: *mut f32, y: *mut f32);
    fn gpu_wait_before_input() -> i32;
    fn gpu_follow_frames(on: i32);
    fn gpu_wait_done() -> i32;
    fn gpu_take_picture() -> i32;
    fn gpu_refresh_time() -> f32;
    fn latency_open(measure: i32);
    fn latency_shown(ns: u64) -> i32;
    fn latency_mark(drawing: i32);
    fn latency_times(out: *mut [u64; 5]) -> i32;
    fn gpu_event(out: *mut Event) -> i32;
    fn gpu_ticks_ns() -> u64;
    fn gpu_focus(console: i32);
    fn gpu_device(keyboard: i32, id: u32, out: *mut u8, size: i32) -> i32;
}
/// The model of a mouse or keyboard, where the system tells SDL.
pub fn device(keyboard: bool, id: u32) -> Option<String> {
    let mut name = [0; 96];
    let known = unsafe { gpu_device(keyboard.into(), id, name.as_mut_ptr(), 96) } != 0;
    let name = name.split(|&b| b == 0).next()?;
    (known && !name.is_empty()).then(|| String::from_utf8_lossy(name).into_owned())
}
/// Before the window opens. `measure` lets the driver note its own times.
pub fn prepare(measure: bool) {
    unsafe { latency_open(measure.into()) }
}
pub fn ticks_ns() -> u64 {
    unsafe { gpu_ticks_ns() }
}
pub fn copy(s: &str) -> bool {
    CString::new(s).is_ok_and(|t| unsafe { gpu_copy(t.as_ptr()) != 0 })
}
/// One of World of Surf's pages in the player's browser.
#[cfg(all(feature = "rooms", feature = "menu-web"))]
pub fn browse(url: &str) -> bool {
    CString::new(url).is_ok_and(|t| unsafe { gpu_browse(t.as_ptr()) != 0 })
}
pub fn paste() -> String {
    let mut b = [0; 2048];
    unsafe {
        gpu_paste(b.as_mut_ptr(), 2048);
    }
    String::from_utf8_lossy(b.split(|&x| x == 0).next().unwrap_or_default()).into_owned()
}
pub fn cursor(edge: u8) {
    unsafe { gpu_cursor(edge as i32) }
}
/// A controller needs no arrow, and it would lie where the mouse was left.
pub fn pointer(show: bool) {
    unsafe { gpu_pointer(show as i32) }
}
/// Started from Steam's controller interface: a Deck, or Big Picture.
pub fn steam() -> bool {
    static STEAM: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    // SAFETY: reads the environment, once.
    *STEAM.get_or_init(|| unsafe { gpu_steam() != 0 })
}
/// Steam's keyboard over the game, beside this field. False where there is none.
pub fn keyboard(field: Option<[f32; 4]>) -> bool {
    let [x, y, w, h] = field.unwrap_or_default();
    unsafe { gpu_keyboard(field.is_some() as i32, x, y, w, h) != 0 }
}
/// Owned pixels, independent of the window, swapchain and renderer.
pub struct Photo(Vec<u8>);
impl Photo {
    pub fn save(mut self, path: &str, tile: &str) -> Result<()> {
        let master = CString::new(path)?;
        let preview = CString::new(tile)?;
        // SAFETY: RGB24 storage and paths are live for this synchronous call.
        check(
            unsafe { photo_save(self.0.as_mut_ptr(), master.as_ptr(), preview.as_ptr()) } != 0,
            "4K PNG write, verification or thumbnail failed",
        )
    }
}

pub struct Video {
    pub fitting: Option<crate::rider::Preview>,
    pub studio: crate::rider::Studio,
    pub glyphs: Vec<Glyph>,
    size: [u32; 2],
    pub blur: bool,
    pub queue: bool,
    pub index_bytes: usize,
    pub visibility_ms: f64,
    pub metrics: Option<crate::telemetry::Driver>,
    font: u32,
    ldr_page: bool,
    dirty: bool,
    active: Vec<Rc<Image>>,
    cache: cache::Cache<Rc<Image>>,
}
fn size<T>(slice: &[T]) -> u32 {
    std::mem::size_of_val(slice) as u32
}
impl Drop for Video {
    fn drop(&mut self) {
        self.active.clear();
        self.cache = cache::Cache::new(0);
        unsafe { gpu_close() }
    }
}
#[derive(Default)]
pub struct View {
    pub eye: V,
    pub pitch: f32,
    pub yaw: f32,
    /// Degrees, clockwise. Only the arena cameras lean.
    pub roll: f32,
    pub fov: f32,
    pub t: f32,
    pub wire: bool,
    pub bright: bool,
    pub specular: bool,
    pub vsync: bool,
    pub lock: bool,
    pub world: bool,
    pub props: bool,
    pub particles: bool,
    /// Cubemaps ignore the room they were taken in.
    pub flat_cubes: bool,
    /// Water reflects only what is on screen, without a mirrored view.
    pub flat_water: bool,
    /// Mirror water that asks for a cubemap only, too.
    pub all_water: bool,
    /// Mirrored views per second, 0 for one each frame.
    pub water_rate: f32,
}
impl Video {
    #[cfg(not(local_replay_only))]
    pub fn new(
        s: &mut Scene,
        validation: bool,
        aa: i32,
        vsync: bool,
        raw: bool,
        budget: usize,
        warm_riders: bool,
    ) -> Result<Self> {
        macro_rules! spv {
            ($n:literal) => {{
                #[cfg(not(feature = "rooms"))]
                let b = include_bytes!(concat!(env!("OUT_DIR"), "/", $n, ".spv"));
                #[cfg(feature = "rooms")]
                let b = include_bytes!(concat!(env!("WOS_SHADER_DIR"), "/", $n, ".spv"));
                Shader {
                    data: b.as_ptr(),
                    len: b.len(),
                }
            }};
        }
        let shaders = [
            spv!("world.vert"),
            spv!("world.frag"),
            spv!("ui.vert"),
            spv!("ui.frag"),
            spv!("solid.frag"),
            spv!("particles.vert"),
            spv!("particles.frag"),
            spv!("capture.frag"),
            spv!("capture_solid.frag"),
            spv!("lamp.vert"),
            spv!("line.vert"),
            spv!("line.frag"),
            spv!("crowd.vert"),
            spv!("lit.frag"),
            spv!("lit_solid.frag"),
            spv!("lit_capture.frag"),
            spv!("lit_capture_solid.frag"),
            spv!("depth.frag"),
            spv!("range.vert"),
            spv!("range.frag"),
            spv!("holes.frag"),
            spv!("rider.vert"),
            spv!("rider.frag"),
        ];
        let mut gpu = Self {
            fitting: None,
            studio: Default::default(),
            glyphs: vec![Glyph::default(); GLYPHS],
            size: [1920, 1200],
            blur: false,
            queue: false,
            metrics: None,
            index_bytes: 0,
            visibility_ms: 0.,
            font: 0,
            ldr_page: false,
            dirty: true,
            active: vec![],
            cache: cache::Cache::new(budget),
        };
        check(
            unsafe {
                gpu_open(
                    shaders.as_ptr(),
                    validation as i32,
                    aa,
                    vsync as i32,
                    raw as i32,
                    crate::rider::ASSET.as_ptr(),
                    crate::rider::ASSET.len() as u32,
                    warm_riders as i32,
                    crate::rider::gear::vertices().as_ptr(),
                    size(crate::rider::gear::vertices()),
                )
            } != 0,
            "SDL GPU startup failed",
        )?;
        let fonts = [
            include_bytes!("../assets/fonts/Roboto.ttf").as_slice(),
            include_bytes!("../assets/fonts/GoogleMed.ttf").as_slice(),
            include_bytes!("../assets/fonts/BebasNeueRegular.ttf").as_slice(),
        ]
        .map(|f| Shader {
            data: f.as_ptr(),
            len: f.len(),
        });
        let mut bitmap = vec![0; (ATLAS_W * ATLAS_H) as usize];
        check(
            unsafe {
                gpu_fonts(
                    gpu.glyphs.as_mut_ptr(),
                    GLYPHS as u32,
                    bitmap.as_mut_ptr(),
                    ATLAS_W,
                    ATLAS_H - crate::ui::marks::HEIGHT,
                    fonts.as_ptr(),
                )
            } != 0,
            "cannot rasterize the embedded WOS font atlas",
        )?;
        crate::ui::marks::install(&mut bitmap);
        gpu.upload(
            s,
            Some(Texture {
                w: ATLAS_W,
                h: ATLAS_H,
                fmt: 1,
                levels: vec![bitmap],
            }),
        )?;
        Ok(gpu)
    }
    pub fn photo_begin(&mut self) {
        // SAFETY: this thread owns the live SDL window throughout photo mode.
        unsafe { gpu_photo_begin() };
    }
    /// At a frame boundary only. No new window, second SDL device or reload
    /// of the player's map. Restore the bindings even on a failed photo load.
    pub fn with_photos<T>(&mut self, run: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let textures = self.active.clone();
        let (font, ldr, dirty) = (self.font, self.ldr_page, self.dirty);
        let fitting = self.fitting.take();
        let (blur, queue) = (self.blur, self.queue);
        self.blur = false;
        self.queue = false;
        // SAFETY: exclusive render-thread access. `textures` keeps all the
        // parked texture handles valid across any number of photo map swaps.
        unsafe { gpu_photo_enter() };
        let result = run(self);
        unsafe { gpu_photo_leave() };
        self.active = textures;
        (self.font, self.ldr_page, self.dirty) = (font, ldr, dirty);
        self.fitting = fitting;
        (self.blur, self.queue) = (blur, queue);
        self.canvas();
        result
    }
    pub fn photo_frame(&mut self, files: &Files, scene: &mut Scene, view: &View) -> Result<Photo> {
        let mut photo = Photo(vec![0; 3840 * 2160 * 3]);
        // SAFETY: the GPU thread owns the targets. Change culling, reflections
        // and the render surface together; never enlarge a preview bitmap.
        check(
            unsafe { gpu_photo_canvas() } != 0,
            "GPU could not allocate 4K targets",
        )?;
        self.size = [3840, 2160];
        scene.forget_mirror();
        let rendered = self.render_to(files, scene, view, &[], None, None, Some(&mut photo));
        scene.forget_mirror();
        self.canvas();
        check(rendered?, "No visible window; restore it and retry")?;
        Ok(photo)
    }
    pub fn photo_pointer(&self, mut x: f32, mut y: f32) -> [f32; 2] {
        // SAFETY: live window, exclusive references for duration of call.
        unsafe { photo_pointer(&mut x, &mut y) };
        [x, y]
    }
    pub fn photo_thumbnail(&mut self, path: &str) -> bool {
        // SAFETY: the SDL GPU copies the decoded pixels before returning.
        CString::new(path).is_ok_and(|name| unsafe { photo_thumbnail(name.as_ptr()) != 0 })
    }
    pub fn canvas(&mut self) -> [f32; 2] {
        unsafe {
            gpu_canvas(self.size.as_mut_ptr());
        }
        self.size.map(|v| v as f32)
    }
    pub fn wait_before_input(&mut self) -> Result<()> {
        check(
            unsafe { gpu_wait_before_input() } != 0,
            "swapchain wait failed",
        )
    }
    pub fn follow_frames(&mut self, on: bool) {
        unsafe { gpu_follow_frames(on.into()) }
    }
    /// Until the card has finished the last frame.
    pub fn wait_done(&mut self) -> Result<()> {
        check(unsafe { gpu_wait_done() } != 0, "frame wait failed")
    }
    /// With vsync: the picture the next frame is drawn on, waiting until one is
    /// free.
    pub fn take_picture(&mut self) -> Result<()> {
        check(unsafe { gpu_take_picture() } != 0, "no picture to draw on")
    }
    /// Until the last frame is on the screen. False if that can't be known.
    pub fn wait_shown(&mut self, most: Duration) -> bool {
        unsafe { latency_shown(most.as_nanos() as u64) != 0 }
    }
    /// Milliseconds between two refreshes of the screen the window is on, 0 if
    /// the system doesn't say.
    pub fn refresh_time(&self) -> f64 {
        unsafe { gpu_refresh_time() }.into()
    }
    /// For measuring: a frame reads its controls, or starts to draw.
    pub fn mark(&self, drawing: bool) {
        unsafe { latency_mark(drawing.into()) }
    }
    /// The driver's times of the last 64 frames in microseconds: number,
    /// controls read, handed over, card starts, card is done.
    pub fn driver_times(&self) -> Vec<[u64; 5]> {
        let mut rows = vec![[0; 5]; 64];
        let n = unsafe { latency_times(rows.as_mut_ptr()) };
        rows.truncate(n as usize);
        rows
    }
    pub fn event(&self) -> Option<Event> {
        let mut ev = unsafe { std::mem::zeroed() };
        (unsafe { gpu_event(&mut ev) } != 0).then_some(ev)
    }
    pub fn focus(&self, console: bool) {
        unsafe { gpu_focus(console as i32) }
    }
    /// Skip visibility, effects and reflections while the browser covers the
    /// screen. Do not acknowledge any pending world uploads on these frames.
    pub fn render_browser(&mut self, vsync: bool, ui: &[Quad]) -> Result<bool> {
        self.index_bytes = 0;
        self.visibility_ms = 0.;
        // SAFETY: same overlay and driver buffers, lifetimes and return codes as gpu_render.
        let ok = unsafe {
            gpu_menu_frame(
                self.font,
                vsync as i32,
                self.queue as i32,
                ui.as_ptr(),
                size(ui),
                self.metrics
                    .as_mut()
                    .map_or(std::ptr::null_mut(), std::ptr::from_mut),
                self.fitting
                    .as_ref()
                    .map_or(std::ptr::null(), |p| &p.instance),
                self.fitting
                    .as_ref()
                    .map_or(std::ptr::null(), |p| &p.palette),
                self.fitting.as_ref().is_some_and(|p| p.gear != 0) as u32,
                self.fitting.as_ref().map_or(0, |p| p.marks),
            )
        };
        check(ok != 0, "menu render failed")?;
        Ok(ok == 1)
    }
    pub fn render(
        &mut self,
        files: &Files,
        s: &mut Scene,
        v: &View,
        ui: &[Quad],
        shot: Option<&str>,
        terrain: Option<&crate::play::surf::Hulls>,
    ) -> Result<bool> {
        self.render_to(files, s, v, ui, shot, terrain, None)
    }
    #[allow(clippy::too_many_arguments)]
    fn render_to(
        &mut self,
        files: &Files,
        s: &mut Scene,
        v: &View,
        ui: &[Quad],
        shot: Option<&str>,
        terrain: Option<&crate::play::surf::Hulls>,
        photo: Option<&mut Photo>,
    ) -> Result<bool> {
        let (sp, cp) = v.pitch.to_radians().sin_cos();
        let (sy, cy) = v.yaw.to_radians().sin_cos();
        let fwd = [cp * cy, cp * sy, -sp];
        let right = [sy, -cy, 0.];
        let up = [sp * cy, sp * sy, cp];
        let (right, up) = if v.roll == 0. {
            (right, up)
        } else {
            let (s, c) = v.roll.to_radians().sin_cos();
            let turn = |a: V, b: V, s: f32| std::array::from_fn(|i| a[i] * c + b[i] * s);
            (turn(right, up, -s), turn(up, right, s))
        };
        // FTE scr_fov_mode 4: horizontal angle at 4:3, padded at 16:10.
        let aspect = self.size[0] as f32 / self.size[1] as f32;
        let tx = (v.fov.to_radians() * 0.5).tan() * (0.75 * aspect);
        let camera = Frustum::new(v.eye, fwd, right, up, tx, aspect, self.size[0] as f32);
        let layers = Layers {
            world: v.world,
            props: v.props,
            particles: v.particles,
        };
        // The startup picker has a UI and device, but no BSP or visibility tree.
        let visibility = self.metrics.is_some().then(std::time::Instant::now);
        if !s.indices.is_empty() {
            self.dirty |= s.update(files, v.eye, v.lock, layers, Some(camera))?;
        }
        if let Some(start) = visibility {
            self.visibility_ms = start.elapsed().as_secs_f64() * 1000.;
        }
        // A screenshot never shows an older reflection.
        // Shared copies of models are not in the mirrored view.
        let mirror = if v.flat_water || s.indices.is_empty() || !s.crowd.is_empty() {
            Mirror::default()
        } else {
            let every = if v.water_rate > 0. && shot.is_none() && photo.is_none() {
                1. / v.water_rate
            } else {
                0.
            };
            s.mirror(&camera, self.size, every, v.all_water)
        };
        let behind = s.behind(&camera, &mirror, v.flat_water);
        s.effects.clear();
        s.draw_zones(camera);
        s.draw_trails(camera, v.t, terrain);
        #[cfg(feature = "rooms")]
        s.draw_arena(v, camera, terrain);
        let expand = |a: V, w: f32| [a[0], a[1], a[2], w];
        let view = [
            expand(v.eye, 0.),
            expand(fwd, 0.),
            expand(right, 1. / tx),
            expand(up, aspect / tx),
            expand(fwd, -1.),
        ];
        let paths = s.paths();
        let (lamps, lamps_at, lamps_size) = part(&s.lights.lamps, &s.lights.changed);
        let (places, places_at, places_size) = part(&s.crowd.places, &s.crowd.changed);
        let (moved, moved_at, moved_size) = part(&s.glows.corners, &s.glows.changed);
        let (riders, palettes, equipped, marks) = if let Some(p) = self.fitting.as_ref() {
            (
                std::slice::from_ref(&p.instance),
                std::slice::from_ref(&p.palette),
                u32::from(p.gear != 0),
                p.marks,
            )
        } else {
            let batch = s.riders();
            (&batch.instances[..], &batch.palettes[..], batch.equipped, 0)
        };
        let f = Frame {
            riders: riders.as_ptr(),
            palettes: palettes.as_ptr(),
            rider_count: riders.len() as u32,
            detailed: palettes.len() as u32,
            equipped,
            marks,
            fitting: self.fitting.is_some() as i32,
            view,
            time: v.t,
            wire: v.wire as i32,
            bright: v.bright as i32,
            specular: v.specular as i32,
            vsync: v.vsync as i32,
            atmosphere: s.atmosphere_for_view(fwd),
            light_tiles: s.lights.tiles(&camera, self.size),
            draw: s.draws.as_ptr(),
            count: s.draws.len() as u32,
            atlas: s.atlas,
            font: self.font,
            blur: self.blur as i32,
            queue: self.queue as i32,
            ldr_page: self.ldr_page as i32,
            opaque_count: s.opaque_count() as u32,
            opaque_dirty: s.opaque_dirty as u32,
            mirror,
            rooms: s.rooms.as_ptr(),
            room_count: if v.flat_cubes {
                0
            } else {
                s.rooms.len() as u32
            },
            paths: paths.as_ptr(),
            herds: s.crowd.herds.as_ptr(),
            herd_count: s.crowd.herds.len() as u32,
            picks: if s.crowd.fresh {
                s.crowd.picks.as_ptr()
            } else {
                std::ptr::null()
            },
            picks_size: size(&s.crowd.picks),
            lamps,
            lamps_at,
            lamps_size,
            places,
            places_at,
            places_size,
            moved,
            moved_at: moved_at + (s.glows.first * size_of::<Vertex>()) as u32,
            moved_size,
            behind,
        };
        let shot = shot.map(CString::new).transpose()?;
        self.index_bytes = if self.dirty {
            size(&s.visible[if s.opaque_dirty { 0 } else { s.opaque_count() }..]) as usize
        } else {
            0
        } + if s.crowd.fresh {
            size(&s.crowd.picks) as usize
        } else {
            0
        };
        let ok = unsafe {
            gpu_render(
                &f,
                if self.dirty {
                    s.visible.as_ptr()
                } else {
                    std::ptr::null()
                },
                size(&s.visible),
                s.effects.as_ptr(),
                size(&s.effects),
                ui.as_ptr(),
                size(ui),
                shot.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                photo.map_or(std::ptr::null_mut(), |p| p.0.as_mut_ptr()),
                self.metrics
                    .as_mut()
                    .map_or(std::ptr::null_mut(), std::ptr::from_mut),
            )
        };
        check(ok != 0, "render failed")?;
        self.dirty = ok == 2;
        if !self.dirty {
            s.paths_sent();
            s.crowd.fresh = false;
            s.lights.changed = 0..0;
            s.crowd.changed = 0..0;
            s.glows.changed = 0..0;
        }
        s.opaque_dirty = self.dirty;
        if self.dirty {
            s.forget_mirror();
        }
        Ok(ok == 1)
    }
}
