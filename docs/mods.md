# Foxhound native mods

This experimental interface loads one trusted Windows x64 mod DLL when starting
a story-mode session. The included Heal mod targets game executable revision
1.0.2.1. Foxhound requires the original executable of that revision.
Both Foxhound and the mod check the title's instruction signatures
before enabling the mod. Gameplay has yet to be verified.

## Build and use the Heal mod

From the repository root in PowerShell, with Foxhound's normal build tools
installed, run these commands.

```powershell
.\scripts\build-launcher.ps1 -Package
$package = Join-Path $PWD 'target\foxhound-windows-x64'
rustc --edition 2024 --target x86_64-pc-windows-msvc --crate-type cdylib -C opt-level=2 -C panic=abort mods\heal.rs -o "$package\heal.dll"
$env:FOXHOUND_MOD = "$package\heal.dll"
& "$package\Foxhound.exe"
```

Click **Play** in Foxhound. Once a player is in the story world, press **F8**
to request a health refill. The result goes to the run log. To disable the mod,
close Foxhound, remove `Env:FOXHOUND_MOD` in PowerShell, and start it again.
Use an absolute path and load DLLs you trust. The selected DLL runs with the
same access as Foxhound.

## DLL interface v1

Export these Windows x64 system calling convention functions.

| Export | Arguments | Result |
| --- | --- | --- |
| `foxhound_mod_open_v1` | title base (`uintptr_t`), image size (`size_t`), TLS index (`uint32_t`) | `int32_t`, return 1 to accept the title |
| `foxhound_mod_key_v1` | Windows virtual key (`uint32_t`) | `int32_t`, return 1 to consume the initial key-down |
| `foxhound_mod_queue_v1` | requested title queue phase (`int32_t`) | `void` |

The host calls the open export before title code starts. The queue callback
runs at the entry to the game's queue routine, may run concurrently and may be
reentered. A call does not guarantee that the calling thread has a live task
queue or that it is running the requested phase. The key callback runs on the
window thread. Queue work on a suitable title thread instead of invoking
gameplay actions from the key handler. Keep callbacks short and do not unwind
across the DLL boundary. An accepted mod stays loaded until process exit.

The Heal routine and queue hook were adapted from ReVIctory, licensed
GPL-3.0-or-later. See [ReVIctory](https://github.com/ReTerryDavis/ReVIctory)
and [LICENSE](../LICENSE).
