#![allow(dead_code)]

use core::sync::atomic::{AtomicPtr, AtomicU32, AtomicU64, Ordering};
use spin::Mutex;

use crate::uri::Fbi128;

#[repr(C, align(64))]
#[derive(Clone, Copy)]
pub struct RouteEntryBin {
    pub jid_hi: u64,
    pub jid_lo: u64,
    pub jid: [u8; 2],
    pub flags: [u8; 4],
    pub target_rna: [u8; 32],
    pub _reserved: [u8; 10],
}

impl RouteEntryBin {
    #[inline]
    pub fn jid_value(&self) -> u16 {
        u16::from_le_bytes(self.jid)
    }

    #[inline]
    pub fn flags_value(&self) -> u32 {
        u32::from_le_bytes(self.flags)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.jid_hi == 0
    }

    #[inline]
    pub fn is_local(&self) -> bool {
        self.flags_value() & 0x1 == 0x1
    }
}

#[repr(C, align(32))]
pub struct L1Entry {
    jid_hi: AtomicU64,
    jid_lo: AtomicU64,
    jid: AtomicU32,
    flags: AtomicU32,
}

impl L1Entry {
    pub const fn empty() -> Self {
        Self {
            jid_hi: AtomicU64::new(0),
            jid_lo: AtomicU64::new(0),
            jid: AtomicU32::new(0),
            flags: AtomicU32::new(0),
        }
    }
}

pub struct L1Table {
    entries: [L1Entry; 1024],
    mask: usize,
}

impl L1Table {
    pub const fn new() -> Self {
        Self {
            entries: [L1Entry::empty(); 1024],
            mask: 1023,
        }
    }

    #[inline(always)]
    pub fn lookup(&self, jid_hi: u64, jid_lo: u64) -> Option<u16> {
        let mut idx = hash_fbi(jid_hi, jid_lo) & self.mask;
        loop {
            let entry = unsafe { self.entries.get_unchecked(idx) };
            let hi = entry.jid_hi.load(Ordering::Acquire);
            if hi == 0 {
                return None;
            }
            let lo = entry.jid_lo.load(Ordering::Acquire);
            if hi == jid_hi && lo == jid_lo {
                let jid = entry.jid.load(Ordering::Acquire) as u16;
                return Some(jid);
            }
            idx = (idx + 1) & self.mask;
        }
    }

    #[inline(always)]
    pub fn insert(&self, jid_hi: u64, jid_lo: u64, jid: u16, flags: u32) {
        let mut idx = hash_fbi(jid_hi, jid_lo) & self.mask;
        loop {
            let entry = unsafe { self.entries.get_unchecked(idx) };
            let hi = entry.jid_hi.load(Ordering::Acquire);
            if hi == 0 || (hi == jid_hi && entry.jid_lo.load(Ordering::Acquire) == jid_lo) {
                entry.jid_lo.store(jid_lo, Ordering::Release);
                entry.jid.store(jid as u32, Ordering::Release);
                entry.flags.store(flags, Ordering::Release);
                entry.jid_hi.store(jid_hi, Ordering::Release);
                return;
            }
            idx = (idx + 1) & self.mask;
        }
    }
}

#[repr(C)]
pub struct L2Header {
    pub magic: [u8; 4],
    pub version: u32,
    pub capacity: u32,
    pub count: u32,
    pub checksum: u64,
    pub created_at: u64,
    pub reserved: [u8; 32],
}

#[derive(Clone, Copy)]
pub struct L2Table {
    pub entries: *const RouteEntryBin,
    pub capacity: usize,
    pub mask: usize,
}

impl L2Table {
    #[inline(always)]
    pub fn lookup(&self, jid_hi: u64, jid_lo: u64) -> Option<(u16, u32)> {
        let mut idx = hash_fbi(jid_hi, jid_lo) & self.mask;
        loop {
            let entry = unsafe { &*self.entries.add(idx) };
            if entry.jid_hi == jid_hi && entry.jid_lo == jid_lo {
                return Some((entry.jid_value(), entry.flags_value()));
            }
            if entry.is_empty() {
                return None;
            }
            idx = (idx + 1) & self.mask;
        }
    }
}

static L1: L1Table = L1Table::new();
static L2: Mutex<Option<L2Table>> = Mutex::new(None);

#[cfg(feature = "std")]
static L2_ACTIVE: AtomicPtr<L2Table> = AtomicPtr::new(core::ptr::null_mut());

#[cfg(feature = "std")]
static L2_MMAP: Mutex<Option<memmap2::Mmap>> = Mutex::new(None);

#[cfg(feature = "std")]
struct L2Slots {
    tables: [Option<Box<L2Table>>; 2],
    maps: [Option<memmap2::Mmap>; 2],
    active: usize,
}

#[cfg(feature = "std")]
impl L2Slots {
    const fn new() -> Self {
        Self {
            tables: [None, None],
            maps: [None, None],
            active: 0,
        }
    }
}

#[cfg(feature = "std")]
static L2_RCU: Mutex<L2Slots> = Mutex::new(L2Slots::new());

pub fn set_l2_from_entries(entries: *const RouteEntryBin, capacity: usize) {
    let table = L2Table {
        entries,
        capacity,
        mask: capacity.saturating_sub(1),
    };
    *L2.lock() = Some(table);
}

#[cfg(feature = "std")]
pub fn load_l2_mmap(path: &str) -> Result<usize, ()> {
    use std::fs::File;
    use xxhash_rust::xxh3::xxh3_64;

    let file = File::open(path).map_err(|_| ())?;
    let mmap = unsafe { memmap2::Mmap::map(&file).map_err(|_| ())? };
    if mmap.len() < core::mem::size_of::<L2Header>() {
        return Err(());
    }
    let header = unsafe { &*(mmap.as_ptr() as *const L2Header) };
    if header.magic != [0x52, 0x41, 0x43, 0x21] {
        return Err(());
    }
    if header.version == 0 {
        return Err(());
    }
    let capacity = header.capacity as usize;
    let entry_size = core::mem::size_of::<RouteEntryBin>();
    let expected = core::mem::size_of::<L2Header>() + capacity * entry_size;
    if mmap.len() < expected {
        return Err(());
    }
    let body = &mmap[core::mem::size_of::<L2Header>()..expected];
    let hash = xxh3_64(body);
    if hash != header.checksum {
        return Err(());
    }
    let entries_ptr = unsafe { mmap.as_ptr().add(core::mem::size_of::<L2Header>()) }
        as *const RouteEntryBin;
    set_l2_from_entries(entries_ptr, capacity);
    *L2_MMAP.lock() = Some(mmap);
    Ok(capacity)
}

#[cfg(feature = "std")]
pub fn load_l2_mmap_rcu(path: &str) -> Result<usize, ()> {
    use std::fs::File;
    use xxhash_rust::xxh3::xxh3_64;

    let file = File::open(path).map_err(|_| ())?;
    let mmap = unsafe { memmap2::Mmap::map(&file).map_err(|_| ())? };
    if mmap.len() < core::mem::size_of::<L2Header>() {
        return Err(());
    }
    let header = unsafe { &*(mmap.as_ptr() as *const L2Header) };
    if header.magic != [0x52, 0x41, 0x43, 0x21] {
        return Err(());
    }
    if header.version == 0 {
        return Err(());
    }
    let capacity = header.capacity as usize;
    let entry_size = core::mem::size_of::<RouteEntryBin>();
    let expected = core::mem::size_of::<L2Header>() + capacity * entry_size;
    if mmap.len() < expected {
        return Err(());
    }
    let body = &mmap[core::mem::size_of::<L2Header>()..expected];
    let hash = xxh3_64(body);
    if hash != header.checksum {
        return Err(());
    }

    let entries_ptr = unsafe { mmap.as_ptr().add(core::mem::size_of::<L2Header>()) }
        as *const RouteEntryBin;

    let table = Box::new(L2Table {
        entries: entries_ptr,
        capacity,
        mask: capacity.saturating_sub(1),
    });

    let mut slots = L2_RCU.lock();
    let next = 1 - slots.active;
    slots.maps[next] = Some(mmap);
    slots.tables[next] = Some(table);

    let table_ptr = slots.tables[next]
        .as_ref()
        .map(|t| &**t as *const L2Table as *mut L2Table)
        .ok_or(())?;

    L2_ACTIVE.store(table_ptr, Ordering::Release);
    slots.active = next;

    Ok(capacity)
}

pub fn lookup_jid(fbi: &Fbi128) -> Option<u16> {
    let (jid_hi, jid_lo) = fbi_split(fbi);
    if let Some(jid) = L1.lookup(jid_hi, jid_lo) {
        return Some(jid);
    }

    #[cfg(feature = "std")]
    {
        let ptr = L2_ACTIVE.load(Ordering::Acquire);
        if !ptr.is_null() {
            let table = unsafe { &*ptr };
            if let Some((jid, flags)) = table.lookup(jid_hi, jid_lo) {
                if flags & 0x1 == 0x1 {
                    L1.insert(jid_hi, jid_lo, jid, flags);
                    return Some(jid);
                }
                return None;
            }
        }
    }

    let table = L2.lock();
    let table = table.as_ref()?;
    if let Some((jid, flags)) = table.lookup(jid_hi, jid_lo) {
        if flags & 0x1 == 0x1 {
            L1.insert(jid_hi, jid_lo, jid, flags);
            return Some(jid);
        }
    }
    None
}

#[inline(always)]
pub fn hash_fbi(jid_hi: u64, jid_lo: u64) -> usize {
    let x = jid_hi ^ jid_lo.rotate_left(13);
    x as usize
}

#[inline(always)]
fn fbi_split(fbi: &Fbi128) -> (u64, u64) {
    let mut hi_bytes = [0u8; 8];
    let mut lo_bytes = [0u8; 8];
    hi_bytes.copy_from_slice(&fbi.bytes[0..8]);
    lo_bytes.copy_from_slice(&fbi.bytes[8..16]);
    (u64::from_be_bytes(hi_bytes), u64::from_be_bytes(lo_bytes))
}
