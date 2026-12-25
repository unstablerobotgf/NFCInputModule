//! Boot-time, fault and power plumbing: ROM DFU entry, the crash recorder, the watchdog and the
//! host's sleep state.

pub mod boot;
pub mod crash;
pub mod power;
pub mod watchdog;
