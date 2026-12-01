//! Foxhound's opt-in native mod interface. See docs/mods.md for the v1 contract.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};

type Open = unsafe extern "system" fn(usize, usize, u32) -> i32;
type Key = unsafe extern "system" fn(u32) -> i32;
type Queue = unsafe extern "system" fn(i32);
static CALLBACKS: OnceLock<(Key, Queue)> = OnceLock::new();

/// Loads and initializes the explicitly configured mod before the title starts.
///
/// # Safety
/// The caller keeps the title image live and has not started any title code.
pub unsafe fn load(base: usize, size: usize) {
    let Some(configured) = std::env::var_os("FOXHOUND_MOD") else {
        return;
    };
    if CALLBACKS.get().is_some() {
        return;
    }
    let path = Path::new(&configured);
    if !path.is_absolute() || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dll")) {
        tracing::warn!("FOXHOUND_MOD must name an absolute DLL path");
        return;
    }
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    // SAFETY: an explicitly configured path with a trailing NUL.
    let dll = unsafe {
        LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32)
    };
    if dll.is_null() {
        let error = std::io::Error::last_os_error();
        tracing::warn!(?path, %error, "could not load Foxhound mod");
        return;
    }

    // SAFETY: the configured mod is trusted to implement the documented v1 ABI.
    let result = unsafe {
        let open = GetProcAddress(dll, c"foxhound_mod_open_v1".as_ptr().cast());
        let key = GetProcAddress(dll, c"foxhound_mod_key_v1".as_ptr().cast());
        let queue = GetProcAddress(dll, c"foxhound_mod_queue_v1".as_ptr().cast());
        match (open, key, queue) {
            (Some(open), Some(key), Some(queue)) => {
                let open: Open = std::mem::transmute(open);
                let callbacks = (std::mem::transmute::<_, Key>(key), std::mem::transmute::<_, Queue>(queue));
                if open(base, size, victory_loader::mod_queue::tls_index()) == 1 {
                    victory_loader::mod_queue::install(base, size, queue_point).map(|()| callbacks)
                } else {
                    Err("the mod declined this title image")
                }
            }
            _ => Err("one or more v1 exports are missing"),
        }
    };
    match result {
        Ok(callbacks) => {
            let _ = CALLBACKS.set(callbacks);
            tracing::info!(?path, "Foxhound mod active");
        }
        Err(reason) => {
            // SAFETY: nothing will call the DLL after an unsuccessful install.
            unsafe { FreeLibrary(dll) };
            tracing::warn!(?path, reason, "Foxhound mod disabled");
        }
    }
}

pub(crate) fn key_down(key: u32) -> bool {
    // SAFETY: successful DLLs stay loaded for the process lifetime.
    CALLBACKS.get().is_some_and(|(callback, _)| unsafe { callback(key) != 0 })
}

extern "system" fn queue_point(phase: i32) {
    if let Some((_, callback)) = CALLBACKS.get() {
        // SAFETY: successful DLLs stay loaded for the process lifetime.
        unsafe { callback(phase) };
    }
}
