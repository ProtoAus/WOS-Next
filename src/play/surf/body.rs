// SPDX-License-Identifier: GPL-2.0-or-later
//! Own just the solver state. The C tick borrows the immutable Rust collision
//! world for synchronous queries; no map data or borrowed pointer escapes.
use super::{Cmd, Hulls, Player, Result, V};
use std::{ffi::c_void, ptr::NonNull};

#[repr(C)]
struct MotionHit {
    fraction: f32,
    normal: V,
    distance: f32,
    began_inside: i32,
    stayed_inside: i32,
    contents: i32,
}

const _: () =
    assert!(size_of::<MotionHit>() == 32 && std::mem::offset_of!(MotionHit, contents) == 28);

type Sweep = unsafe extern "C" fn(
    *const c_void,
    *const V,
    *const V,
    *const V,
    *const V,
    i32,
    *mut MotionHit,
);
type Contents = unsafe extern "C" fn(*const c_void, *const V) -> i32;
unsafe extern "C" {
    fn motion_local_create() -> *mut c_void;
    fn motion_local_reset(body: *mut c_void);
    #[cfg(any(feature = "checker", all(test, feature = "rooms")))]
    fn motion_arena_read(body: *const c_void, out: *mut [f32; 14]);
    #[cfg(feature = "rooms")]
    fn motion_arena_restore(body: *mut c_void, data: *const [f32; 14]) -> i32;
    fn motion_local_destroy(body: *mut c_void);
    fn motion_local_copy(to: *mut c_void, from: *const c_void);
    fn motion_local_pose(body: *mut c_void, player: *const Player);
    fn motion_local_step(
        body: *mut c_void,
        player: *mut Player,
        cmd: *const Cmd,
        carry: *const V,
        ramp: *mut V,
        hulls: *const c_void,
        sweep: Sweep,
        contents: Contents,
    ) -> i32;
}

unsafe extern "C" fn sweep(
    ctx: *const c_void,
    from: *const V,
    to: *const V,
    mins: *const V,
    maxs: *const V,
    ladder: i32,
    out: *mut MotionHit,
) {
    // SAFETY: local_sweep lends four readable float[3]s, an exclusive
    // result, and the same shared Hulls borrow supplied in Body::step.
    let hulls = unsafe { &*ctx.cast::<Hulls>() };
    let (a, b, lo, hi) = unsafe { (*from, *to, *mins, *maxs) };
    let h = hulls.sweep(a, b, lo, hi, ladder != 0);
    unsafe {
        out.write(MotionHit {
            fraction: h.time,
            normal: h.normal,
            distance: h.distance,
            began_inside: h.stuck as i32,
            stayed_inside: h.all_solid as i32,
            contents: h.contents,
        })
    };
}

unsafe extern "C" fn contents(ctx: *const c_void, point: *const V) -> i32 {
    // SAFETY: same shared borrow; point is a readable float[3].
    unsafe { (&*ctx.cast::<Hulls>()).contents(*point) }
}

pub(super) struct Body(NonNull<c_void>);
// SAFETY: unique heap allocation with no thread affinity or stored pointers.
// A prepared map moves from a loading thread to the game, never shared.
unsafe impl Send for Body {}
// SAFETY: a shared body is only ever read, as the source of copy() or an arena
// record. Everything that writes to it takes &mut self.
unsafe impl Sync for Body {}

impl Body {
    pub fn new() -> Result<Self> {
        NonNull::new(unsafe { motion_local_create() })
            .map(Self)
            .ok_or_else(|| "could not allocate Surf movement state".into())
    }
    pub fn reset(&mut self) {
        unsafe { motion_local_reset(self.0.as_ptr()) };
    }
    pub fn copy(&mut self, from: &Self) {
        unsafe { motion_local_copy(self.0.as_ptr(), from.0.as_ptr()) };
    }
    pub fn pose(&mut self, p: &Player) {
        unsafe { motion_local_pose(self.0.as_ptr(), p) };
    }
    #[cfg(any(feature = "checker", all(test, feature = "rooms")))]
    pub fn arena_read(&self) -> [f32; 14] {
        let mut out = [0.; 14];
        // SAFETY: a live body and a writable fixed-length record. No pointers retained.
        unsafe { motion_arena_read(self.0.as_ptr(), &mut out) };
        out
    }
    #[cfg(feature = "rooms")]
    pub fn arena_restore(&mut self, data: &[f32; 14]) -> bool {
        // SAFETY: uniquely owned body; native side bounds-checks before conversion.
        unsafe { motion_arena_restore(self.0.as_ptr(), data) != 0 }
    }
    pub fn step(&mut self, hulls: &Hulls, p: &mut Player, c: &Cmd, carry: V, ramp: &mut V) -> bool {
        // SAFETY: unique live body, disjoint input/output. Neither callback
        // outlives this call or mutates the borrowed collision world.
        unsafe {
            motion_local_step(
                self.0.as_ptr(),
                p,
                c,
                &carry,
                ramp,
                std::ptr::from_ref(hulls).cast(),
                sweep,
                contents,
            ) != 0
        }
    }
}
impl Drop for Body {
    fn drop(&mut self) {
        unsafe { motion_local_destroy(self.0.as_ptr()) };
    }
}
