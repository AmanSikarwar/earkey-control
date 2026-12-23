//! Input worker: finds enrolled earphones, blocks the selected buttons and forwards the rest.

pub mod control;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod device;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod forward;
pub mod inventory;
pub mod layout;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod proxy;
pub mod report;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod run;
pub mod selection;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod session;
