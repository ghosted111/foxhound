// SPDX-License-Identifier: GPL-3.0-or-later
// Heal and its title signatures are adapted from ReVIctory title_cheats.rs.

const CHECKS: &[(usize, &[u8])] = &[
    (0x13b_41f0, &[0x48, 0x85, 0xc9, 0x74, 0x04, 0x8b, 0x02, 0x89, 0x01, 0xc3]),
    (0x4380, &[0xc3]),
    (0x301_19e0, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x35, 0x4a, 0x54, 0xb4, 0x07, 0x48, 0x85, 0xf6, 0x74, 0x0f, 0x8b, 0x8e, 0x9c, 0x00, 0x00, 0x00, 0xe8, 0x32, 0xe0, 0xe2, 0x01, 0x84, 0xc0, 0x74, 0x08, 0x48, 0x83, 0xc4, 0x20, 0x5b, 0x5f, 0x5e, 0xc3]),
    (0x4e3_fa30, &[0x56, 0x48, 0x83, 0xec, 0x20, 0xe8, 0x46, 0x81, 0xf7, 0xff, 0x48, 0x85, 0xc0, 0x75, 0x0e, 0x48, 0x85, 0xc0, 0x0f, 0x95, 0xc0, 0x20, 0xc8, 0x48, 0x83, 0xc4, 0x20, 0x5e, 0xc3, 0x48, 0x8b, 0x48, 0x20, 0x48, 0x89, 0xc6, 0xe8, 0x07, 0x00, 0x00, 0x00, 0x89, 0xc1, 0x48, 0x89, 0xf0, 0xeb, 0xdf]),
    (0x2b8_3c90, &[0x48, 0x83, 0xec, 0x28, 0x31, 0xd2, 0xe8, 0x25, 0x5a, 0xed, 0xfe, 0x48, 0x85, 0xc0, 0x74, 0x0c, 0x48, 0x89, 0xc1, 0x48, 0x83, 0xc4, 0x28, 0xe9, 0x04, 0x6b, 0xce, 0xfe, 0x90, 0x48, 0x83, 0xc4, 0x28, 0xc3]),
];

use std::ffi::c_void;
use std::io::Write;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

const QUEUE: usize = 0x2e_5b80;
const PLAYER: usize = 0xab5_6e38;
const PHASE: i32 = 4;
const FALLBACK: usize = 0xab5_6e40;

static TITLE: OnceLock<(usize, u32)> = OnceLock::new();
static PENDING: AtomicBool = AtomicBool::new(false);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn ReadProcessMemory(
        process: *mut c_void,
        source: *const c_void,
        dest: *mut c_void,
        length: usize,
        copied: *mut usize,
    ) -> i32;
}

fn read(at: usize, out: &mut [u8]) -> bool {
    let mut copied = 0;
    // SAFETY: only the destination buffer is dereferenced directly, by Windows.
    unsafe {
        ReadProcessMemory(GetCurrentProcess(), at as _, out.as_mut_ptr().cast(), out.len(), &mut copied) != 0
            && copied == out.len()
    }
}

fn read_u64(at: usize) -> Option<u64> {
    let mut bytes = [0; 8];
    read(at, &mut bytes).then(|| u64::from_le_bytes(bytes))
}

fn read_u32(at: usize) -> Option<u32> {
    let mut bytes = [0; 4];
    read(at, &mut bytes).then(|| u32::from_le_bytes(bytes))
}

fn report(message: &str) {
    let _ = writeln!(std::io::stderr(), "Foxhound Heal: {message}");
}

#[unsafe(no_mangle)]
pub extern "system" fn foxhound_mod_open_v1(base: usize, size: usize, tls_index: u32) -> i32 {
    if PLAYER + 8 > size || FALLBACK + 32 * 4 > size {
        return 0;
    }
    for &(at, expected) in CHECKS {
        let mut actual = vec![0; expected.len()];
        if at + expected.len() > size || !read(base + at, &mut actual) || actual != expected {
            report("this title's heal routines differ from the supported revision");
            return 0;
        }
    }
    i32::from(TITLE.set((base, tls_index)).is_ok())
}

#[unsafe(no_mangle)]
pub extern "system" fn foxhound_mod_key_v1(key: u32) -> i32 {
    if key != 0x77 {
        return 0;
    }
    PENDING.store(true, Ordering::Release);
    1
}

fn has_queue(base: usize, index: u32) -> Option<bool> {
    let tls: usize;
    // SAFETY: GS points at the Windows x64 TEB, including the TLS-array pointer.
    unsafe { core::arch::asm!("mov {}, qword ptr gs:[0x58]", out(reg) tls, options(nostack, readonly, preserves_flags)) };
    if tls == 0 {
        return None;
    }
    let block = read_u64(tls + index as usize * 8)? as usize;
    let mut initialized = [0];
    if block == 0 || !read(block + 8, &mut initialized) || initialized[0] == 0 {
        return None;
    }
    let table = read_u64(block + 0x1400)? as usize;
    if table == 0 {
        return None;
    }
    if read_u64(table + PHASE as usize * 8)? != 0 {
        return Some(true);
    }
    let phase = read_u32(base + FALLBACK + PHASE as usize * 4)?;
    Some(phase < 32 && read_u64(table + phase as usize * 8)? != 0)
}

#[repr(C)]
struct Closure {
    data: *const u32,
    invoke: extern "system" fn(*const u32),
    copy: usize,
    finish: usize,
}

#[unsafe(no_mangle)]
pub extern "system" fn foxhound_mod_queue_v1(_phase: i32) {
    if !PENDING.load(Ordering::Acquire) {
        return;
    }
    let Some(&(base, index)) = TITLE.get() else { return };
    if has_queue(base, index) != Some(true) || !PENDING.swap(false, Ordering::AcqRel) {
        return;
    }
    let capture = 0;
    let closure = Closure { data: &capture, invoke: heal, copy: base + 0x13b_41f0, finish: base + 0x4380 };
    // SAFETY: the host checked the queue fingerprint before installing its
    // callback, and this title thread has the correct queue. The game copies
    // the closure before returning. PENDING is clear during the nested call.
    unsafe {
        let enqueue: extern "system" fn(i32, *const Closure) = std::mem::transmute(base + QUEUE);
        enqueue(PHASE, &closure);
    }
}

extern "system" fn heal(_: *const u32) {
    let Some(&(base, _)) = TITLE.get() else { return };
    let Some(player) = read_u64(base + PLAYER).filter(|&p| p != 0) else {
        report("no player in the world");
        return;
    };
    let Some(id) = read_u32(player as usize + 0x9c) else {
        report("could not read the player ID");
        return;
    };
    // SAFETY: the routines matched their fingerprints at startup, and the
    // callback runs in the game's own cheat queue.
    unsafe {
        let guard: extern "system" fn(u32) -> u8 = std::mem::transmute(base + 0x4e3_fa30);
        if guard(id) & 1 != 0 {
            report("the game refused to heal the player in the current state");
            return;
        }
        let refill: extern "system" fn(usize) = std::mem::transmute(base + 0x2b8_3c90);
        refill(player as usize);
    }
    report("called the game's health refill");
}
