//! Enumerates audio sessions across all active render endpoints.

use std::collections::HashSet;

use super::AudioSource;

/// Lists capturable audio sessions on all active render endpoints.
///
/// Unlike the default-endpoint-only APIs, this walks every active render
/// endpoint, so applications routed to a communications or secondary device
/// are included too. The result is deduplicated and sorted.
pub fn list_sources() -> Result<Vec<AudioSource>, String> {
    #[cfg(windows)]
    {
        windows_impl::enumerate_sources().map(dedupe_sources)
    }
    #[cfg(not(windows))]
    {
        Err("audio source enumeration is only supported on Windows".to_owned())
    }
}

/// Removes duplicate sources that share an endpoint and process id, then sorts.
///
/// The first source for each `(endpoint_id, pid)` pair wins. Sorting is
/// case-insensitive by process name, then session display name.
pub fn dedupe_sources(sources: Vec<AudioSource>) -> Vec<AudioSource> {
    let mut seen = HashSet::new();
    let mut unique: Vec<AudioSource> = sources
        .into_iter()
        .filter(|source| seen.insert((source.endpoint_id.clone(), source.pid)))
        .collect();

    unique.sort_by_cached_key(|source| {
        (
            source.process_name.to_lowercase(),
            source.display_name.to_lowercase(),
            source.endpoint_name.to_lowercase(),
            source.endpoint_id.clone(),
            source.pid,
        )
    });

    unique
}

#[cfg(windows)]
mod windows_impl {
    use std::ffi::c_void;

    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Foundation::{CloseHandle, PROPERTYKEY, RPC_E_CHANGED_MODE};
    use windows::Win32::Media::Audio::{
        AudioSessionStateExpired, DEVICE_STATE_ACTIVE, IAudioSessionControl2,
        IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eRender,
    };
    use windows::Win32::System::Com::StructuredStorage::{
        PropVariantClear, PropVariantToStringAlloc,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize, STGM_READ,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::core::{Interface as _, PWSTR};

    use super::super::AudioSource;

    /// Enumerates sessions once, initializing COM for the calling thread.
    pub(super) fn enumerate_sources() -> Result<Vec<AudioSource>, String> {
        let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let uninitialize = if init.is_ok() {
            true
        } else if init == RPC_E_CHANGED_MODE {
            // COM is already initialized on this thread (as STA), which is still
            // usable. Only a successful CoInitializeEx may be balanced.
            false
        } else {
            return Err(format!("failed to initialize COM: {}", init.message()));
        };

        let result = unsafe { enumerate_sources_inner() };
        if uninitialize {
            unsafe { CoUninitialize() };
        }
        result
    }

    unsafe fn enumerate_sources_inner() -> Result<Vec<AudioSource>, String> {
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(
                |error| format!("failed to create the audio device enumerator: {error}"),
            )?;
        let devices = unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
            .map_err(|error| format!("failed to enumerate audio endpoints: {error}"))?;

        let count = unsafe { devices.GetCount() }
            .map_err(|error| format!("failed to count audio endpoints: {error}"))?;

        let mut sources = Vec::new();
        for index in 0..count {
            let Ok(device) = (unsafe { devices.Item(index) }) else {
                continue;
            };
            unsafe { collect_device_sessions(&device, &mut sources) };
        }
        Ok(sources)
    }

    /// Appends every live session on `device` to `out`.
    unsafe fn collect_device_sessions(device: &IMMDevice, out: &mut Vec<AudioSource>) {
        let endpoint_id = unsafe { device.GetId() }
            .ok()
            .and_then(|id| unsafe { pwstr_to_string(id) });
        let Some(endpoint_id) = endpoint_id.filter(|id| !id.is_empty()) else {
            return;
        };

        let endpoint_name = unsafe { device_friendly_name(device) }
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| endpoint_id.clone());

        let Ok(manager) = (unsafe { device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) })
        else {
            return;
        };
        let Ok(sessions) = (unsafe { manager.GetSessionEnumerator() }) else {
            return;
        };
        let Ok(count) = (unsafe { sessions.GetCount() }) else {
            return;
        };

        for index in 0..count {
            let Ok(control) = (unsafe { sessions.GetSession(index) }) else {
                continue;
            };
            let Ok(state) = (unsafe { control.GetState() }) else {
                continue;
            };
            if state == AudioSessionStateExpired {
                continue;
            }
            let Ok(control2) = control.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let Ok(pid) = (unsafe { control2.GetProcessId() }) else {
                continue;
            };
            if pid == 0 {
                continue;
            }

            let session_name = (unsafe { control.GetDisplayName() })
                .ok()
                .and_then(|name| unsafe { pwstr_to_string(name) })
                .map(|name| name.trim().to_owned())
                .unwrap_or_default();
            let process_name = (unsafe { process_executable_name(pid) }).unwrap_or_else(|| {
                if session_name.is_empty() {
                    format!("pid {pid}")
                } else {
                    session_name.clone()
                }
            });
            let display_name = if session_name.is_empty() {
                process_name.clone()
            } else {
                session_name
            };

            out.push(AudioSource {
                endpoint_id: endpoint_id.clone(),
                endpoint_name: endpoint_name.clone(),
                process_name,
                pid,
                display_name,
            });
        }
    }

    /// Reads `PKEY_Device_FriendlyName` from the endpoint's property store.
    unsafe fn device_friendly_name(device: &IMMDevice) -> Option<String> {
        let store = unsafe { device.OpenPropertyStore(STGM_READ) }.ok()?;
        unsafe { property_store_string(&store, &PKEY_Device_FriendlyName) }
    }

    unsafe fn property_store_string(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
        let mut value = unsafe { store.GetValue(key) }.ok()?;
        let text = unsafe { PropVariantToStringAlloc(&value) }
            .ok()
            .and_then(|text| unsafe { pwstr_to_string(text) });
        let _ = unsafe { PropVariantClear(&mut value) };
        text
    }

    /// Returns the executable basename of `pid` (e.g. `Discord.exe`).
    unsafe fn process_executable_name(pid: u32) -> Option<String> {
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;

        let mut buffer = vec![0u16; 32_768];
        let mut length = u32::try_from(buffer.len()).ok()?;
        let query = unsafe {
            QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(buffer.as_mut_ptr()),
                &mut length,
            )
        };
        let _ = unsafe { CloseHandle(process) };
        query.ok()?;

        let path = String::from_utf16_lossy(&buffer[..length as usize]);
        let name = path.rsplit(['\\', '/']).next().unwrap_or(&path).trim();
        (!name.is_empty()).then(|| name.to_owned())
    }

    /// Copies a COM-owned wide string and frees the original allocation.
    unsafe fn pwstr_to_string(value: PWSTR) -> Option<String> {
        if value.is_null() {
            return None;
        }
        let text = unsafe { value.to_string() }.ok();
        unsafe { CoTaskMemFree(Some(value.0 as *const c_void)) };
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn lists_sources_on_dev_machine() {
        let v = list_sources().unwrap();
        for s in &v {
            println!("{} | {} | pid={}", s.endpoint_name, s.process_name, s.pid);
        }
    }

    #[test]
    fn dedupes_same_endpoint_and_pid() {
        let a = AudioSource {
            endpoint_id: "e1".into(),
            endpoint_name: "Speakers".into(),
            process_name: "Discord.exe".into(),
            pid: 10,
            display_name: "Discord".into(),
        };
        let b = AudioSource {
            display_name: "Discord".into(),
            ..a.clone()
        };
        let c = AudioSource {
            endpoint_id: "e2".into(),
            pid: 10,
            ..a.clone()
        };
        let out = dedupe_sources(vec![a.clone(), b, c.clone()]);
        assert_eq!(out.len(), 2);
        assert!(out.contains(&a) && out.contains(&c));
    }

    #[test]
    fn sorts_by_process_then_display_name() {
        let first = AudioSource {
            endpoint_id: "e1".into(),
            endpoint_name: "Speakers".into(),
            process_name: "Discord.exe".into(),
            pid: 10,
            display_name: "Discord".into(),
        };
        let second = AudioSource {
            display_name: "Discord Voice".into(),
            pid: 5,
            ..first.clone()
        };
        let third = AudioSource {
            endpoint_id: "e2".into(),
            endpoint_name: "Headset".into(),
            process_name: "zoom.exe".into(),
            pid: 7,
            display_name: "zoom".into(),
        };

        let out = dedupe_sources(vec![third, second, first]);
        let pids: Vec<u32> = out.iter().map(|source| source.pid).collect();
        assert_eq!(pids, vec![10, 5, 7]);
    }
}
