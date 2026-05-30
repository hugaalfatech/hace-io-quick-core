#![allow(dead_code)]

#[cfg(feature = "watcher")]
use notify::{RecursiveMode, Result as NotifyResult, Watcher, RecommendedWatcher};

#[cfg(feature = "watcher")]
use std::path::PathBuf;

#[cfg(feature = "watcher")]
use std::sync::mpsc::channel;

#[cfg(feature = "watcher")]
use std::thread;

#[cfg(feature = "watcher")]
use crate::route::load_l2_mmap_rcu;

#[cfg(feature = "watcher")]
pub fn start_route_watcher(path: &str) -> Result<(), ()> {
    let path = PathBuf::from(path);
    let (tx, rx) = channel();

    let mut watcher: RecommendedWatcher =
        Watcher::new(tx, notify::Config::default()).map_err(|_| ())?;
    watcher
        .watch(&path, RecursiveMode::NonRecursive)
        .map_err(|_| ())?;

    thread::spawn(move || {
        for event in rx {
            if event.is_ok() {
                let _ = load_l2_mmap_rcu(path.to_string_lossy().as_ref());
            }
        }
    });

    Ok(())
}

#[cfg(not(feature = "watcher"))]
pub fn start_route_watcher(_path: &str) -> Result<(), ()> {
    Err(())
}
