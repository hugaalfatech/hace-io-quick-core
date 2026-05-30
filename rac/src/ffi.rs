#![allow(dead_code)]

use alloc::vec::Vec;
use core::ptr;
use spin::Mutex;

use hace_fem_raci_envelope::{RacEnvelope, RacLevel, RacSealState};
use hace_fem_raci_jid_linker::resolve_qid;
use hace_fem_racin_shared_memory::SharedMemory;

use crate::loader::{execute_envelope, execute_envelope_with_shared};
use crate::route::{load_l2_mmap_rcu, RouteEntryBin};
use crate::uri::resolve_uri_to_jid;
use crate::watch::start_route_watcher;

const DEFAULT_SHM_SIZE: usize = 1024 * 1024; // 1MB

struct ShmState {
    buf: Vec<u8>,
    cursor: usize,
}

impl ShmState {
    fn new(size: usize) -> Self {
        Self {
            buf: vec![0u8; size],
            cursor: 0,
        }
    }

    fn write(&mut self, data: &[u8]) -> Result<u32, ()> {
        let start = self.cursor;
        let end = start.saturating_add(data.len());
        if end > self.buf.len() {
            return Err(());
        }
        if !data.is_empty() {
            self.buf[start..end].copy_from_slice(data);
        }
        self.cursor = end;
        Ok(start as u32)
    }

    fn ptr_at(&mut self, offset: u32) -> *mut u8 {
        let off = offset as usize;
        if off >= self.buf.len() {
            return ptr::null_mut();
        }
        unsafe { self.buf.as_mut_ptr().add(off) }
    }
}

static SHM: Mutex<Option<ShmState>> = Mutex::new(None);

fn with_shm_mut<F, R>(f: F) -> R
where
    F: FnOnce(&mut ShmState) -> R,
{
    let mut guard = SHM.lock();
    if guard.is_none() {
        *guard = Some(ShmState::new(DEFAULT_SHM_SIZE));
    }
    f(guard.as_mut().expect("shm init"))
}

#[no_mangle]
pub extern "C" fn rac_init(jid_table_path: *const core::ffi::c_char) -> i32 {
    with_shm_mut(|_| {});
    #[cfg(feature = "std")]
    {
        if jid_table_path.is_null() {
            return -1;
        }
        let path = unsafe { cstr_to_str(jid_table_path) };
        match load_routes_from_file(path) {
            Ok(count) => {
                let _ = count;
                0
            }
            Err(_) => -1,
        }
    }
    #[cfg(not(feature = "std"))]
    {
        let _ = jid_table_path;
        -1
    }
}

#[no_mangle]
pub extern "C" fn rac_start_watch(path: *const core::ffi::c_char) -> i32 {
    if path.is_null() {
        return -1;
    }
    let p = unsafe { cstr_to_str(path) };
    if start_route_watcher(p).is_ok() {
        0
    } else {
        -1
    }
}

#[no_mangle]
pub extern "C" fn rac_resolve_alias(alias: *const core::ffi::c_char) -> u16 {
    if alias.is_null() {
        return 0;
    }
    let alias = unsafe { cstr_to_str(alias) };
    resolve_qid(alias).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn rac_resolve_uri(rac_uri: *const core::ffi::c_char) -> u16 {
    if rac_uri.is_null() {
        return 0;
    }
    let uri = unsafe { cstr_to_str(rac_uri) };
    resolve_uri_to_jid(uri).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn rac_fan_call(
    alias: *const core::ffi::c_char,
    payload: *const u8,
    len: u32,
) -> i32 {
    if alias.is_null() {
        return -1;
    }
    let alias = unsafe { cstr_to_str(alias) };
    let jid = resolve_qid(alias).unwrap_or(0);
    if jid == 0 {
        return -1;
    }
    rac_execute_raci(jid, payload, len)
}

#[no_mangle]
pub extern "C" fn rac_call_uri(
    rac_uri: *const core::ffi::c_char,
    payload: *const u8,
    len: u32,
) -> i32 {
    if rac_uri.is_null() {
        return -1;
    }
    let uri = unsafe { cstr_to_str(rac_uri) };
    let jid = resolve_uri_to_jid(uri).unwrap_or(0);
    if jid == 0 {
        return -1;
    }
    rac_execute_raci(jid, payload, len)
}

#[no_mangle]
pub extern "C" fn rac_execute_raci(jid: u16, payload: *const u8, len: u32) -> i32 {
    if payload.is_null() && len > 0 {
        return -1;
    }
    let env = RacEnvelope {
        meid: 0,
        fan: jid,
        flags: 0,
        schema_id: 0,
        ara_mask: 0b11,
        rac_level: RacLevel::Raci as u32,
        seal_state: RacSealState::Raw as u32,
        execution_id: 1,
        hlc: 1,
        payload_len: len,
        payload_offset: 0,
        payload_ptr: payload as u64,
    };
    execute_envelope(&env).unwrap_or(-1)
}

#[no_mangle]
pub extern "C" fn rac_execute_racin(env: *mut RacEnvelope) -> i32 {
    if env.is_null() {
        return -1;
    }
    let env = unsafe { &*env };
    let mut result = -1;
    with_shm_mut(|state| {
        let mut shm = SharedMemory::new(state.buf.as_mut_slice());
        result = execute_envelope_with_shared(env, Some(&mut shm)).unwrap_or(-1);
    });
    result
}

#[no_mangle]
pub extern "C" fn rac_shm_write(
    data: *const u8,
    len: u32,
    out_offset: *mut u32,
) -> i32 {
    if data.is_null() || out_offset.is_null() {
        return -1;
    }
    let slice = unsafe { core::slice::from_raw_parts(data, len as usize) };
    let mut res = -1;
    with_shm_mut(|state| {
        if let Ok(offset) = state.write(slice) {
            unsafe { *out_offset = offset; }
            res = 0;
        }
    });
    res
}

#[no_mangle]
pub extern "C" fn rac_shm_ptr(offset: u32) -> *mut u8 {
    let mut ptr_out = ptr::null_mut();
    with_shm_mut(|state| {
        ptr_out = state.ptr_at(offset);
    });
    ptr_out
}

unsafe fn cstr_to_str<'a>(ptr: *const core::ffi::c_char) -> &'a str {
    let mut len = 0usize;
    let mut p = ptr as *const u8;
    while *p != 0 {
        len += 1;
        p = p.add(1);
    }
    let bytes = core::slice::from_raw_parts(ptr as *const u8, len);
    core::str::from_utf8_unchecked(bytes)
}

#[cfg(feature = "std")]
fn load_routes_from_file(path: &str) -> Result<usize, ()> {
    use std::fs;

    load_l2_mmap_rcu(path).map_err(|_| ())
}

#[cfg(feature = "std")]
fn parse_route_entry(_chunk: &[u8]) -> Result<RouteEntryBin, ()> {
    Err(())
}
