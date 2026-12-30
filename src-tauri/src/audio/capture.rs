//! Per-process WASAPI loopback capture.
//!
//! The capture thread initializes COM in the MTA, activates a process-loopback
//! audio client with `ActivateAudioInterfaceAsync`, and feeds the read loop's
//! buffers through `downmix` → `Resampler` → `Chunker` into a bounded channel.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use crossbeam_channel::Sender;

use super::AudioSource;
use crate::state::CaptureStatus;

/// Default render endpoints tracked while a capture is running.
#[derive(Clone, Debug, PartialEq, Eq)]
struct DefaultEndpoints {
    console: Option<String>,
    communications: Option<String>,
}

impl DefaultEndpoints {
    /// Returns whether either tracked default render endpoint differs from the baseline.
    fn changed_since(&self, baseline: &Self) -> bool {
        self.console != baseline.console || self.communications != baseline.communications
    }
}

/// Handle to a running capture thread. Dropping it stops and joins the thread.
pub struct CaptureHandle {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl CaptureHandle {
    /// Signals the capture thread to stop and waits for it to finish.
    pub fn stop(mut self) {
        self.stop_and_join();
    }

    fn stop_and_join(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for CaptureHandle {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

/// Starts process-loopback capture for `source`.
///
/// The target PID is resolved by process name (a live session on `source`'s
/// endpoint is preferred, otherwise the first process with that name). A
/// `"pid <n>"` source name targets that PID directly, which the headless probe
/// uses for explicit-PID captures. Status changes (running or error) are
/// delivered through `on_status` from the capture thread.
pub fn start_capture(
    source: &AudioSource,
    sink: Sender<Vec<f32>>,
    on_status: Box<dyn Fn(CaptureStatus) + Send + Sync>,
) -> Result<CaptureHandle, String> {
    #[cfg(windows)]
    {
        windows_impl::start(source, sink, on_status)
    }
    #[cfg(not(windows))]
    {
        let _ = (source, sink, on_status);
        Err("audio capture is only supported on Windows".to_owned())
    }
}

/// Returns whether `pid` refers to a live process.
pub fn process_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        windows_impl::process_alive(pid)
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        false
    }
}

/// Resolves a source to a live PID by process name.
///
/// A live audio session for that process name on the source's endpoint wins;
/// otherwise the first running process with that executable name is returned.
pub fn resolve_pid(source: &AudioSource) -> Option<u32> {
    #[cfg(windows)]
    {
        windows_impl::resolve_pid(source)
    }
    #[cfg(not(windows))]
    {
        let _ = source;
        None
    }
}

#[cfg(windows)]
mod windows_impl {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use crossbeam_channel::Sender;
    use windows::Win32::Foundation::{
        CloseHandle, HANDLE, RPC_E_CHANGED_MODE, STILL_ACTIVE, WAIT_FAILED, WAIT_OBJECT_0,
    };
    use windows::Win32::Media::Audio::{
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
        AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
        AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS,
        AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, ActivateAudioInterfaceAsync, DEVICE_STATE_ACTIVE,
        ERole, IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
        IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
        IMMDeviceEnumerator, MMDeviceEnumerator, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
        VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVE_FORMAT_PCM, eCommunications, eConsole, eRender,
    };
    use windows::Win32::Media::KernelStreaming::{
        KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE,
    };
    use windows::Win32::Media::Multimedia::{
        KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT,
    };
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{
        BLOB, CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize,
    };
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{
        CreateEventW, GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, SetEvent,
        WaitForSingleObject,
    };
    use windows::Win32::System::Variant::VT_BLOB;
    use windows::core::{IUnknown, Interface, PCWSTR, PWSTR};

    use super::super::resample::{Chunker, Resampler, downmix};
    use super::{CaptureHandle, DefaultEndpoints};
    use crate::audio::AudioSource;
    use crate::state::CaptureStatus;

    const CHECK_INTERVAL: Duration = Duration::from_millis(500);
    const WAIT_TIMEOUT_MS: u32 = 20;
    const ACTIVATION_TIMEOUT_MS: u32 = 10_000;
    const CHUNK_LEN: usize = 320;

    pub(super) fn start(
        source: &AudioSource,
        sink: Sender<Vec<f32>>,
        on_status: Box<dyn Fn(CaptureStatus) + Send + Sync>,
    ) -> Result<CaptureHandle, String> {
        let pid = target_pid(source)?;
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let thread_source = source.clone();
        let join = thread::Builder::new()
            .name("audio-capture".into())
            .spawn(move || capture_thread(thread_source, pid, sink, thread_stop, on_status))
            .map_err(|error| format!("failed to spawn the audio capture thread: {error}"))?;

        Ok(CaptureHandle {
            stop,
            join: Some(join),
        })
    }

    fn capture_thread(
        source: AudioSource,
        pid: u32,
        sink: Sender<Vec<f32>>,
        stop: Arc<AtomicBool>,
        on_status: Box<dyn Fn(CaptureStatus) + Send + Sync>,
    ) {
        // COM is initialized and balanced entirely on this thread.
        let _com = match ComGuard::new() {
            Ok(guard) => guard,
            Err(message) => {
                on_status(CaptureStatus::error(message));
                return;
            }
        };

        match Capture::new(&source, pid, sink, stop) {
            Ok(mut capture) => {
                on_status(CaptureStatus::running(source));
                if let Err(message) = capture.read_loop() {
                    on_status(CaptureStatus::error(message));
                }
            }
            Err(message) => on_status(CaptureStatus::error(message)),
        }

        // Drop the callback while COM is still initialized; the capture's own
        // COM interfaces are dropped at the end of the match arm above.
        drop(on_status);
    }

    /// Uses the supplied PID only for direct "pid <n>" sources (the probe's
    /// explicit-PID path); all named sources are re-resolved by process name,
    /// as a stale saved source must be.
    fn target_pid(source: &AudioSource) -> Result<u32, String> {
        let pid = source.pid;
        if pid != 0
            && process_alive(pid)
            && (source.process_name.trim().is_empty()
                || source.process_name.trim() == format!("pid {pid}"))
        {
            return Ok(pid);
        }

        resolve_pid(source).ok_or_else(|| {
            if source.process_name.trim().is_empty() {
                format!("process {pid} is not running")
            } else {
                format!("{} is not running", source.process_name)
            }
        })
    }

    /// Returns whether a process is alive by opening it and checking its exit
    /// code against `STILL_ACTIVE`.
    pub(super) fn process_alive(pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
        else {
            return false;
        };
        let mut exit_code = 0u32;
        let query = unsafe { GetExitCodeProcess(handle, &mut exit_code) };
        let _ = unsafe { CloseHandle(handle) };
        query.is_ok() && exit_code == STILL_ACTIVE.0 as u32
    }

    /// Prefers a live session for the process name on the source's endpoint,
    /// then falls back to the first running process with that name.
    pub(super) fn resolve_pid(source: &AudioSource) -> Option<u32> {
        if let Ok(sessions) = crate::audio::sessions::list_sources() {
            let session = sessions.iter().find(|session| {
                session.endpoint_id == source.endpoint_id
                    && names_match(&session.process_name, &source.process_name)
                    && process_alive(session.pid)
            });
            if let Some(session) = session {
                return Some(session.pid);
            }
        }
        first_process_named(&source.process_name)
    }

    fn first_process_named(process_name: &str) -> Option<u32> {
        if process_name.trim().is_empty() {
            return None;
        }
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
            let mut entry = PROCESSENTRY32W {
                dwSize: size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut found = None;
            if Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    let name = pe_exe_name(&entry);
                    if names_match(&name, process_name) && process_alive(entry.th32ProcessID) {
                        found = Some(entry.th32ProcessID);
                        break;
                    }
                    if Process32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snapshot);
            found
        }
    }

    fn pe_exe_name(entry: &PROCESSENTRY32W) -> String {
        let end = entry
            .szExeFile
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(entry.szExeFile.len());
        String::from_utf16_lossy(&entry.szExeFile[..end])
    }

    fn names_match(left: &str, right: &str) -> bool {
        !left.trim().is_empty()
            && !right.trim().is_empty()
            && normalized_name(left) == normalized_name(right)
    }

    fn normalized_name(name: &str) -> String {
        let lower = name.trim().to_ascii_lowercase();
        lower
            .strip_suffix(".exe")
            .map(str::to_owned)
            .unwrap_or(lower)
    }

    fn to_wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn display_name(source: &AudioSource) -> String {
        if source.process_name.trim().is_empty() {
            format!("process {}", source.pid)
        } else {
            source.process_name.clone()
        }
    }

    fn default_endpoint_id(enumerator: &IMMDeviceEnumerator, role: ERole) -> Option<String> {
        let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, role) }.ok()?;
        let id = unsafe { device.GetId() }.ok()?;
        unsafe { pwstr_to_string(id) }
    }

    fn current_default_endpoints(enumerator: &IMMDeviceEnumerator) -> DefaultEndpoints {
        DefaultEndpoints {
            console: default_endpoint_id(enumerator, eConsole),
            communications: default_endpoint_id(enumerator, eCommunications),
        }
    }

    fn endpoint_active(enumerator: &IMMDeviceEnumerator, endpoint_wide: &[u16]) -> bool {
        let Ok(device) = (unsafe { enumerator.GetDevice(PCWSTR(endpoint_wide.as_ptr())) }) else {
            return false;
        };
        matches!(unsafe { device.GetState() }, Ok(state) if state == DEVICE_STATE_ACTIVE)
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

    struct ComGuard {
        uninitialize: bool,
    }

    impl ComGuard {
        fn new() -> Result<Self, String> {
            let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if init.is_ok() {
                Ok(Self { uninitialize: true })
            } else if init == RPC_E_CHANGED_MODE {
                // The thread already has COM initialized, which is still
                // usable; only a successful CoInitializeEx may be balanced.
                Ok(Self {
                    uninitialize: false,
                })
            } else {
                Err(format!("failed to initialize COM: {}", init.message()))
            }
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.uninitialize {
                unsafe { CoUninitialize() };
            }
        }
    }

    struct OwnedHandle(HANDLE);

    impl OwnedHandle {
        fn event(manual_reset: bool) -> Result<Self, String> {
            let handle = unsafe { CreateEventW(None, manual_reset, false, PCWSTR::null()) }
                .map_err(|error| format!("failed to create an audio event: {error}"))?;
            Ok(Self(handle))
        }
    }

    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                let _ = unsafe { CloseHandle(self.0) };
            }
        }
    }

    struct MixFormatGuard(*mut windows::Win32::Media::Audio::WAVEFORMATEX);

    impl Drop for MixFormatGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CoTaskMemFree(Some(self.0 as *const c_void)) };
            }
        }
    }

    #[windows::core::implement(IActivateAudioInterfaceCompletionHandler)]
    struct ActivationHandler {
        event: usize,
    }

    impl IActivateAudioInterfaceCompletionHandler_Impl for ActivationHandler_Impl {
        fn ActivateCompleted(
            &self,
            _operation: windows::core::Ref<'_, IActivateAudioInterfaceAsyncOperation>,
        ) -> windows::core::Result<()> {
            unsafe { SetEvent(HANDLE(self.event as *mut c_void))? };
            Ok(())
        }
    }

    #[derive(Clone, Copy)]
    enum SampleEncoding {
        Float32,
        Pcm16,
        Pcm24,
        Pcm32,
    }

    struct FormatInfo {
        channels: u16,
        sample_rate: u32,
        bits_per_sample: u16,
        block_align: u16,
        encoding: SampleEncoding,
    }

    impl FormatInfo {
        fn from_pointer(
            pointer: *const windows::Win32::Media::Audio::WAVEFORMATEX,
        ) -> Result<Self, String> {
            use windows::Win32::Media::Audio::WAVEFORMATEXTENSIBLE;

            if pointer.is_null() {
                return Err("the audio endpoint returned no mix format".to_owned());
            }
            let format = unsafe { pointer.read_unaligned() };
            let tag = u32::from(format.wFormatTag);
            let bits = format.wBitsPerSample;
            let encoding = if tag == WAVE_FORMAT_IEEE_FLOAT {
                if bits != 32 {
                    return Err(format!("unsupported float mix format with {bits} bits"));
                }
                SampleEncoding::Float32
            } else if tag == WAVE_FORMAT_PCM {
                pcm_encoding(bits)?
            } else if tag == WAVE_FORMAT_EXTENSIBLE {
                if format.cbSize < 22 {
                    return Err("invalid extensible audio mix format".to_owned());
                }
                let extensible =
                    unsafe { (pointer as *const WAVEFORMATEXTENSIBLE).read_unaligned() };
                let subformat =
                    unsafe { std::ptr::read_unaligned(std::ptr::addr_of!(extensible.SubFormat)) };
                if subformat == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
                    if bits != 32 {
                        return Err(format!(
                            "unsupported extensible float format with {bits} bits"
                        ));
                    }
                    SampleEncoding::Float32
                } else if subformat == KSDATAFORMAT_SUBTYPE_PCM {
                    pcm_encoding(bits)?
                } else {
                    return Err("unsupported extensible audio mix format".to_owned());
                }
            } else {
                return Err(format!("unsupported audio mix format tag 0x{tag:04x}"));
            };

            let channels = format.nChannels;
            let sample_rate = format.nSamplesPerSec;
            let block_align = format.nBlockAlign;
            let bytes_per_sample = usize::from(bits).div_ceil(8);
            let required_align = usize::from(channels) * bytes_per_sample;
            if channels == 0
                || sample_rate == 0
                || block_align == 0
                || usize::from(block_align) < required_align
            {
                return Err(format!(
                    "invalid audio mix format: channels={channels}, rate={sample_rate}, bits={bits}, align={block_align}"
                ));
            }

            Ok(Self {
                channels,
                sample_rate,
                bits_per_sample: bits,
                block_align,
                encoding,
            })
        }
    }

    fn pcm_encoding(bits: u16) -> Result<SampleEncoding, String> {
        match bits {
            16 => Ok(SampleEncoding::Pcm16),
            24 => Ok(SampleEncoding::Pcm24),
            32 => Ok(SampleEncoding::Pcm32),
            _ => Err(format!("unsupported PCM mix format with {bits} bits")),
        }
    }

    fn decode_samples(bytes: &[u8], format: &FormatInfo) -> Vec<f32> {
        let channels = usize::from(format.channels);
        let frame_size = usize::from(format.block_align);
        let sample_size = usize::from(format.bits_per_sample).div_ceil(8);
        let frames = bytes.len() / frame_size;
        let mut out = Vec::with_capacity(frames * channels);

        for frame in 0..frames {
            let frame_start = frame * frame_size;
            for channel in 0..channels {
                let offset = frame_start + channel * sample_size;
                let sample = match format.encoding {
                    SampleEncoding::Float32 => f32::from_le_bytes([
                        bytes[offset],
                        bytes[offset + 1],
                        bytes[offset + 2],
                        bytes[offset + 3],
                    ]),
                    SampleEncoding::Pcm16 => {
                        i16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as f32 / 32_768.0
                    }
                    SampleEncoding::Pcm24 => {
                        let value = i32::from_le_bytes([
                            0,
                            bytes[offset],
                            bytes[offset + 1],
                            bytes[offset + 2],
                        ]) >> 8;
                        value as f32 / 8_388_608.0
                    }
                    SampleEncoding::Pcm32 => {
                        let value = i32::from_le_bytes([
                            bytes[offset],
                            bytes[offset + 1],
                            bytes[offset + 2],
                            bytes[offset + 3],
                        ]);
                        value as f32 / 2_147_483_648.0
                    }
                };
                out.push(sample);
            }
        }
        out
    }

    struct Capture {
        source: AudioSource,
        pid: u32,
        sink: Sender<Vec<f32>>,
        stop: Arc<AtomicBool>,
        client: IAudioClient,
        capture_client: IAudioCaptureClient,
        sample_event: OwnedHandle,
        enumerator: IMMDeviceEnumerator,
        endpoint_wide: Vec<u16>,
        defaults_at_start: DefaultEndpoints,
        format: FormatInfo,
        resampler: Resampler,
        chunker: Chunker,
        last_check: Instant,
    }

    impl Capture {
        fn new(
            source: &AudioSource,
            pid: u32,
            sink: Sender<Vec<f32>>,
            stop: Arc<AtomicBool>,
        ) -> Result<Self, String> {
            if !process_alive(pid) {
                return Err(format!("{} is not running", display_name(source)));
            }
            let endpoint_wide = to_wide(&source.endpoint_id);
            let enumerator: IMMDeviceEnumerator =
                unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(
                    |error| format!("failed to create the audio device enumerator: {error}"),
                )?;
            let device = unsafe { enumerator.GetDevice(PCWSTR(endpoint_wide.as_ptr())) }.map_err(
                |error| {
                    format!(
                        "audio endpoint {} is unavailable: {error}",
                        source.endpoint_name
                    )
                },
            )?;
            let state = unsafe { device.GetState() }
                .map_err(|error| format!("failed to read audio endpoint state: {error}"))?;
            if state != DEVICE_STATE_ACTIVE {
                return Err(format!(
                    "audio endpoint {} is not active",
                    source.endpoint_name
                ));
            }
            // Track both default render roles so a default-device change stops
            // capture even when the selected source is on a non-default or
            // communications endpoint.
            let defaults_at_start = current_default_endpoints(&enumerator);

            // Process loopback is not endpoint-bound, but the endpoint's mix
            // format is used to initialize the client and to detect endpoint
            // loss while capturing.
            let endpoint_client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
                .map_err(|error| {
                    format!("failed to activate the endpoint audio client: {error}")
                })?;
            let mix_format = unsafe { endpoint_client.GetMixFormat() }
                .map_err(|error| format!("failed to read the endpoint mix format: {error}"))?;
            let mix_format = MixFormatGuard(mix_format);
            let format = FormatInfo::from_pointer(mix_format.0)?;

            let sample_event = OwnedHandle::event(false)?;
            let activate_event = OwnedHandle::event(true)?;
            let handler: IActivateAudioInterfaceCompletionHandler = ActivationHandler {
                event: activate_event.0.0 as usize,
            }
            .into();

            let activation_params = AUDIOCLIENT_ACTIVATION_PARAMS {
                ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
                Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                    ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                        TargetProcessId: pid,
                        ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                    },
                },
            };
            // `PROPVARIANT::drop` calls `PropVariantClear`, which would free the
            // stack-owned `pBlobData` below. `ManuallyDrop` keeps the blob's
            // lifetime tied to this stack frame, as the activation API expects.
            let mut prop = std::mem::ManuallyDrop::new(PROPVARIANT::default());
            unsafe {
                let variant = &mut *prop.Anonymous.Anonymous;
                variant.vt = VT_BLOB;
                variant.Anonymous.blob = BLOB {
                    cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                    pBlobData: (&activation_params as *const AUDIOCLIENT_ACTIVATION_PARAMS)
                        as *mut u8,
                };
            }

            let operation = unsafe {
                ActivateAudioInterfaceAsync(
                    VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
                    &IAudioClient::IID,
                    Some(&*prop),
                    &handler,
                )
            }
            .map_err(|error| format!("failed to start process loopback activation: {error}"))?;

            let wait = unsafe { WaitForSingleObject(activate_event.0, ACTIVATION_TIMEOUT_MS) };
            if wait != WAIT_OBJECT_0 {
                return Err("timed out waiting for process loopback activation".to_owned());
            }

            let mut activate_result = windows::core::HRESULT(0);
            let mut unknown: Option<IUnknown> = None;
            unsafe { operation.GetActivateResult(&mut activate_result, &mut unknown) }.map_err(
                |error| format!("failed to read the process loopback activation result: {error}"),
            )?;
            if activate_result.is_err() {
                return Err(format!(
                    "process loopback activation failed: {}",
                    activate_result.message()
                ));
            }
            let client: IAudioClient = unknown
                .ok_or_else(|| "process loopback activation returned no audio client".to_owned())?
                .cast()
                .map_err(|error| {
                    format!("failed to get the process loopback audio client: {error}")
                })?;

            let flags = AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, mix_format.0, None) }
                .map_err(|error| {
                    format!("failed to initialize the process loopback client: {error}")
                })?;

            let capture_client: IAudioCaptureClient = unsafe { client.GetService() }
                .map_err(|error| format!("failed to get the audio capture client: {error}"))?;
            unsafe { client.SetEventHandle(sample_event.0) }
                .map_err(|error| format!("failed to register the capture event: {error}"))?;
            unsafe { client.Start() }
                .map_err(|error| format!("failed to start process loopback capture: {error}"))?;

            let resampler = Resampler::new(format.sample_rate, 16_000);
            let capture = Self {
                source: source.clone(),
                pid,
                sink,
                stop,
                client,
                capture_client,
                sample_event,
                enumerator,
                endpoint_wide,
                defaults_at_start,
                format,
                resampler,
                chunker: Chunker::new(CHUNK_LEN),
                last_check: Instant::now(),
            };
            Ok(capture)
        }

        fn read_loop(&mut self) -> Result<(), String> {
            loop {
                if self.stop.load(Ordering::Acquire) {
                    return Ok(());
                }

                let wait = unsafe { WaitForSingleObject(self.sample_event.0, WAIT_TIMEOUT_MS) };
                if wait == WAIT_FAILED {
                    return Err("failed while waiting for captured audio".to_owned());
                }

                loop {
                    if self.stop.load(Ordering::Acquire) {
                        return Ok(());
                    }
                    let next = unsafe { self.capture_client.GetNextPacketSize() }
                        .map_err(|error| format!("failed to read captured packet size: {error}"))?;
                    if next == 0 {
                        break;
                    }

                    let mut data: *mut u8 = std::ptr::null_mut();
                    let mut frames = 0u32;
                    let mut flags = 0u32;
                    unsafe {
                        self.capture_client.GetBuffer(
                            &mut data,
                            &mut frames,
                            &mut flags,
                            None,
                            None,
                        )
                    }
                    .map_err(|error| format!("failed to read captured audio: {error}"))?;

                    if frames > 0 {
                        let channels = usize::from(self.format.channels);
                        let silent =
                            flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
                        let samples = if silent {
                            vec![0.0f32; frames as usize * channels]
                        } else {
                            let len = frames as usize * usize::from(self.format.block_align);
                            let bytes = unsafe { std::slice::from_raw_parts(data, len) };
                            decode_samples(bytes, &self.format)
                        };

                        let mono = downmix(&samples, self.format.channels);
                        let resampled = self.resampler.process(&mono);
                        for chunk in self.chunker.push(&resampled) {
                            let _ = self.sink.try_send(chunk);
                        }
                    }

                    unsafe { self.capture_client.ReleaseBuffer(frames) }
                        .map_err(|error| format!("failed to release captured audio: {error}"))?;
                }

                if self.last_check.elapsed() >= CHECK_INTERVAL {
                    if !process_alive(self.pid) {
                        return Err(format!("{} exited", display_name(&self.source)));
                    }
                    if !endpoint_active(&self.enumerator, &self.endpoint_wide) {
                        return Err(format!(
                            "audio endpoint {} is no longer available",
                            self.source.endpoint_name
                        ));
                    }
                    if current_default_endpoints(&self.enumerator)
                        .changed_since(&self.defaults_at_start)
                    {
                        return Err("default audio device changed".to_owned());
                    }
                    self.last_check = Instant::now();
                }
            }
        }
    }

    impl Drop for Capture {
        fn drop(&mut self) {
            let _ = unsafe { self.client.Stop() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    fn own_process_name() -> String {
        std::env::current_exe()
            .expect("current executable path")
            .file_name()
            .expect("executable file name")
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn default_endpoint_change_detection() {
        let baseline = DefaultEndpoints {
            console: Some("speakers".into()),
            communications: Some("headset".into()),
        };
        assert!(!baseline.changed_since(&baseline));

        let console_changed = DefaultEndpoints {
            console: Some("hdmi".into()),
            ..baseline.clone()
        };
        assert!(console_changed.changed_since(&baseline));

        let communications_changed = DefaultEndpoints {
            communications: Some("usb".into()),
            ..baseline.clone()
        };
        assert!(communications_changed.changed_since(&baseline));

        let missing = DefaultEndpoints {
            console: None,
            communications: None,
        };
        assert!(missing.changed_since(&baseline));
        assert!(!missing.changed_since(&missing));
    }

    #[test]
    #[cfg(windows)]
    fn process_alive_reports_live_and_dead_processes() {
        assert!(process_alive(std::process::id()));
        assert!(!process_alive(0));
        assert!(!process_alive(u32::MAX));
    }

    #[test]
    #[cfg(windows)]
    fn resolve_pid_falls_back_to_process_name() {
        let name = own_process_name();
        let source = AudioSource {
            endpoint_id: "missing-endpoint".into(),
            endpoint_name: "Missing".into(),
            process_name: name.clone(),
            pid: 0,
            display_name: name,
        };

        let pid = resolve_pid(&source).expect("the test process should be found by name");
        assert!(process_alive(pid));
    }
}
