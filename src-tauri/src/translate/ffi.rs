//! Safe wrapper around the C ABI of `ct2_shim.dll`.

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int};
use std::path::Path;

#[repr(C)]
struct RawCt2Shim {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn ct2_shim_create(
        model_dir: *const c_char,
        threads: c_int,
        err: *mut c_char,
        err_len: usize,
    ) -> *mut RawCt2Shim;
    fn ct2_shim_free(shim: *mut RawCt2Shim);
    fn ct2_shim_translate(
        shim: *mut RawCt2Shim,
        text: *const c_char,
        err: *mut c_char,
        err_len: usize,
    ) -> *mut c_char;
    fn ct2_shim_free_string(text: *mut c_char);
}

const ERROR_BUFFER_LEN: usize = 1024;

/// Owns a `Ct2Shim` created by the native library.
pub struct Shim {
    raw: *mut RawCt2Shim,
}

impl Shim {
    /// Loads the model directory. `threads` is clamped to at least 1.
    pub fn new(model_dir: &Path, threads: usize) -> Result<Self, String> {
        let model_dir = CString::new(model_dir.to_string_lossy().as_bytes())
            .map_err(|_| "model directory contains a NUL byte".to_string())?;
        let threads = if threads == 0 {
            1
        } else {
            c_int::try_from(threads).unwrap_or(c_int::MAX)
        };
        let mut err = [0 as c_char; ERROR_BUFFER_LEN];
        let raw =
            unsafe { ct2_shim_create(model_dir.as_ptr(), threads, err.as_mut_ptr(), err.len()) };
        if raw.is_null() {
            return Err(error_from_buffer(&err));
        }
        Ok(Self { raw })
    }

    /// Translates one UTF-8 string.
    pub fn translate(&self, text: &str) -> Result<String, String> {
        let text = CString::new(text).map_err(|_| "input text contains a NUL byte".to_string())?;
        let mut err = [0 as c_char; ERROR_BUFFER_LEN];
        let translated =
            unsafe { ct2_shim_translate(self.raw, text.as_ptr(), err.as_mut_ptr(), err.len()) };
        if translated.is_null() {
            return Err(error_from_buffer(&err));
        }
        // Copy before handing the buffer back to the C allocator.
        let output = unsafe { CStr::from_ptr(translated) }
            .to_string_lossy()
            .into_owned();
        unsafe { ct2_shim_free_string(translated) };
        Ok(output)
    }
}

impl Drop for Shim {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe { ct2_shim_free(self.raw) };
        }
    }
}

fn error_from_buffer(buffer: &[c_char]) -> String {
    let message = unsafe { CStr::from_ptr(buffer.as_ptr()) }
        .to_string_lossy()
        .trim()
        .to_string();
    if message.is_empty() {
        "ct2_shim call failed without an error message".to_string()
    } else {
        message
    }
}
