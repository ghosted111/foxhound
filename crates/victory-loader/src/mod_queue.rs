//! Optional task-queue callback, adapted from ReVIctory's queue_hook (GPL-3.0-or-later).

use windows_sys::Win32::System::Diagnostics::Debug::{FlushInstructionCache, ReadProcessMemory};
use windows_sys::Win32::System::Memory::{
    MEM_RELEASE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, VirtualFree, VirtualProtect,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::{console_insn, tls};

const QUEUE: usize = 0x2e_5b80;
const HEAD: &[u8] = &[
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x48, 0x48, 0x89, 0xd7, 0x8b, 0x05,
    0x9a, 0x2f, 0xb2, 0x06, 0x65, 0x48, 0x8b, 0x14, 0x25, 0x58, 0, 0, 0, 0x89, 0xce,
    0x48, 0x8b, 0x04, 0xc2, 0x80, 0xb8, 0x08, 0, 0, 0, 0, 0x75, 0x05, 0xe8, 0xe5, 0x5d,
    0x2f, 0x05, 0x65, 0x48, 0x8b, 0x04, 0x25, 0x58, 0, 0, 0, 0x48, 0x8b, 0x08, 0x48,
    0x8b, 0x81, 0, 0x14,
];

pub fn tls_index() -> u32 {
    tls::image_tls_index()
}

/// Checks the title's queue fingerprint and installs a callback before the title starts.
///
/// # Safety
/// The main image spans the supplied range and has not started. The callback
/// must remain valid for the life of the image and must not unwind.
pub unsafe fn install(
    base: usize,
    size: usize,
    callback: extern "system" fn(i32),
) -> Result<(), &'static str> {
    if QUEUE + HEAD.len() > size {
        return Err("task queue outside the title image");
    }
    let at = base + QUEUE;
    let mut actual = [0u8; HEAD.len()];
    // SAFETY: Windows checks the source range and copies into a buffer of the same length.
    let process = unsafe { GetCurrentProcess() };
    if unsafe { ReadProcessMemory(process, at as _, actual.as_mut_ptr().cast(), actual.len(), std::ptr::null_mut()) } == 0
        || !tls::same_code(&actual, HEAD)
    {
        return Err("task queue differs from the supported game revision");
    }
    let stub = console_insn::near(at).ok_or("no space near the task queue")?;
    let Some(jump) = console_insn::jump(at, stub) else {
        // SAFETY: the unused allocation has no callers.
        unsafe { VirtualFree(stub as _, 0, MEM_RELEASE) };
        return Err("task queue stub is out of reach");
    };
    // Save both title arguments, align the stack and reserve Windows x64 shadow space.
    let mut code = vec![0x51, 0x52, 0x48, 0x83, 0xec, 0x28, 0x48, 0xb8];
    code.extend((callback as usize as u64).to_le_bytes());
    code.extend([0xff, 0xd0, 0x48, 0x83, 0xc4, 0x28, 0x5a, 0x59]);
    code.extend(&HEAD[..5]);
    let Some(back) = console_insn::jump(stub + code.len(), at + 5) else {
        // SAFETY: the unused allocation has no callers.
        unsafe { VirtualFree(stub as _, 0, MEM_RELEASE) };
        return Err("task queue return is out of reach");
    };
    code.extend(back);
    let mut old = 0;
    // SAFETY: fresh stub memory and verified title instructions, before title execution.
    unsafe {
        std::ptr::copy_nonoverlapping(code.as_ptr(), stub as *mut u8, code.len());
        if VirtualProtect(stub as _, code.len(), PAGE_EXECUTE_READ, &mut old) == 0
            || FlushInstructionCache(process, stub as _, code.len()) == 0
        {
            VirtualFree(stub as _, 0, MEM_RELEASE);
            return Err("Windows could not prepare the task queue stub");
        }
        if VirtualProtect(at as _, jump.len(), PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            VirtualFree(stub as _, 0, MEM_RELEASE);
            return Err("Windows refused to make the task queue writable");
        }
        std::ptr::copy_nonoverlapping(jump.as_ptr(), at as *mut u8, jump.len());
        VirtualProtect(at as _, jump.len(), old, &mut old);
        FlushInstructionCache(process, at as _, jump.len());
    }
    Ok(())
}
