//! Diagnostics vendor interface: one bulk pair, WinUSB on Windows (MS OS 2.0), libusb on Linux, WebUSB in
//! Chromium. Both directions carry `trace` frames: host commands on OUT, replies and events on IN.

pub mod antenna;
pub mod fault;
pub mod trace;

use core::mem::MaybeUninit;
use core::sync::atomic::Ordering::Relaxed;

use embassy_time::{Duration, Instant};
use embassy_usb::driver::{Driver, Endpoint, EndpointIn, EndpointOut};
use embassy_usb::msos::{CompatibleIdFeatureDescriptor, PropertyData, RegistryPropertyFeatureDescriptor};
use embassy_usb::types::StringIndex;
use embassy_usb::{Builder, Handler};

use trace::{ty, PIPE};
use crate::usb::UsbDriver;

pub const PROTOCOL_VERSION: u8 = 0;
const GUID: &str = "{E4FD66D1-881D-4545-B88A-EA0A3FB2693D}";
/// Vendor request code for WebUSB; MS OS 2.0 uses its own (`usb::MSOS_VENDOR_CODE`).
pub const WEBUSB_VENDOR_CODE: u8 = 0x02;

/// WebUSB platform capability (UUID 3408b638-09a9-47a0-8bfd-a0768815b665, bcdVersion 1.00), no landing page.
/// Same bytes as embassy-usb's `class::web_usb`, which would add an extra empty interface for them.
const WEBUSB_CAPABILITY: [u8; 21] = [
    0x00, 0x38, 0xB6, 0x08, 0x34, 0xA9, 0x09, 0xA0, 0x47, 0x8B, 0xFD, 0xA0, 0x76, 0x88, 0x15, 0xB6, 0x65, 0x00, 0x01,
    WEBUSB_VENDOR_CODE, 0,
];

pub struct State {
    control: MaybeUninit<Strings>,
}

impl State {
    pub const fn new() -> Self {
        Self { control: MaybeUninit::uninit() }
    }
}

struct Strings {
    name: StringIndex,
}

impl Handler for Strings {
    fn get_string(&mut self, index: StringIndex, _lang_id: u16) -> Option<&str> {
        (index == self.name).then_some("NFC Input Module Diagnostics")
    }
}

pub struct Endpoints<'d, D: Driver<'d>> {
    pub ep_in: D::EndpointIn,
    pub ep_out: D::EndpointOut,
}

pub fn add<'d, D: Driver<'d>>(builder: &mut Builder<'d, D>, state: &'d mut State) -> Endpoints<'d, D> {
    let name = builder.string();
    let mut func = builder.function(0xFF, 0, 0);
    func.msos_feature(CompatibleIdFeatureDescriptor::new("WINUSB", ""));
    func.msos_feature(RegistryPropertyFeatureDescriptor::new("DeviceInterfaceGUIDs", PropertyData::RegMultiSz(&[GUID])));
    let mut iface = func.interface();
    let mut alt = iface.alt_setting(0xFF, 0, 0, Some(name));
    alt.bos_capability(embassy_usb::descriptor::capability_type::PLATFORM, &WEBUSB_CAPABILITY);
    let ep_in = alt.endpoint_bulk_in(None, 64);
    let ep_out = alt.endpoint_bulk_out(None, 64);
    drop(func);
    builder.handler(state.control.write(Strings { name }));
    Endpoints { ep_in, ep_out }
}

/// Drains the trace pipe to bulk IN. A ZLP follows a full packet when the pipe runs dry, so host reads
/// larger than 64 bytes complete instead of waiting for more data.
#[embassy_executor::task]
pub async fn tx_task(mut ep: <UsbDriver as Driver<'static>>::EndpointIn) -> ! {
    let mut buf = [0u8; 64];
    loop {
        ep.wait_enabled().await;
        loop {
            let dropped = trace::DROPPED.swap(0, Relaxed);
            if dropped != 0 && !trace::push(ty::DROPPED, &[&trace::now_us().to_le_bytes(), &dropped.to_le_bytes()]) {
                trace::DROPPED.fetch_add(dropped, Relaxed);
            }
            let n = PIPE.read(&mut buf).await;
            if ep.write(&buf[..n]).await.is_err() {
                break;
            }
            if n == buf.len() && PIPE.is_empty() && ep.write(&[]).await.is_err() {
                break;
            }
        }
    }
}

/// Parses host commands from bulk OUT. Frames may span packets; anything malformed resets the parser.
#[embassy_executor::task]
pub async fn rx_task(mut ep: <UsbDriver as Driver<'static>>::EndpointOut) -> ! {
    let mut pkt = [0u8; 64];
    let mut acc = [0u8; 256];
    loop {
        ep.wait_enabled().await;
        let mut have = 0usize;
        loop {
            let Ok(n) = ep.read(&mut pkt).await else { break };
            if have + n > acc.len() {
                have = 0;
                error(0, 2).await; // frame larger than 252 bytes
                continue;
            }
            acc[have..have + n].copy_from_slice(&pkt[..n]);
            have += n;
            while have >= 4 {
                let len = usize::from(u16::from_le_bytes([acc[2], acc[3]]));
                if 4 + len > acc.len() {
                    have = 0;
                    error(acc[0], 2).await;
                    break;
                }
                if have < 4 + len {
                    break;
                }
                command(acc[0], &acc[4..4 + len]).await;
                acc.copy_within(4 + len..have, 0);
                have -= 4 + len;
            }
        }
    }
}

/// `[command type][code][reason text, code 3 only]`: code 1 unknown command, 2 bad length, 3 bad value.
async fn error(kind: u8, code: u8) {
    trace::push_wait(ty::ERROR, &[&[kind, code]]).await;
}

async fn command(kind: u8, p: &[u8]) {
    match kind {
        ty::PING => trace::push_wait(ty::PONG, &[p]).await,
        // [protocol][trace mask u32][uptime us u64][version NUL board name]
        ty::GET_INFO => {
            let up = Instant::now().as_micros().to_le_bytes();
            let mask = trace::MASK.load(Relaxed).to_le_bytes();
            let ver = env!("CARGO_PKG_VERSION").as_bytes();
            trace::push_wait(ty::INFO, &[&[PROTOCOL_VERSION], &mask, &up, ver, &[0], crate::board::NAME.as_bytes()]).await;
        }
        ty::SET_TRACE if p.len() == 4 => {
            trace::MASK.store(u32::from_le_bytes([p[0], p[1], p[2], p[3]]), Relaxed);
            trace::push_wait(ty::TRACE_MASK, &[p]).await;
        }
        // [ms u16]: 60-byte frames [seq u32][pattern] as fast as USB takes them, then [frames u32][elapsed us u32]
        ty::STREAM_TEST if p.len() == 2 => {
            let ms = u64::from(u16::from_le_bytes([p[0], p[1]]));
            let t0 = Instant::now();
            let mut seq = 0u32;
            let mut body = [0u8; 56];
            for (i, b) in body.iter_mut().enumerate() {
                *b = i as u8;
            }
            while t0.elapsed() < Duration::from_millis(ms) {
                trace::push_wait(ty::STREAM, &[&seq.to_le_bytes(), &body]).await;
                seq = seq.wrapping_add(1);
            }
            let us = t0.elapsed().as_micros() as u32;
            trace::push_wait(ty::STREAM_DONE, &[&seq.to_le_bytes(), &us.to_le_bytes()]).await;
        }
        // [drop_rx][bad_crc][flip_tx][delay us u16][remaining u16]; empty = read back
        ty::SET_FAULT if p.is_empty() || p.len() == 7 => {
            if let Ok(b) = <&[u8; 7]>::try_from(p) {
                crate::diag::fault::set(crate::diag::fault::Faults::from_bytes(b));
            }
            trace::push_wait(ty::FAULT_STATE, &[&crate::diag::fault::get().to_bytes()]).await;
        }
        // [period ms u16 (0 off)][flags: b0 hold field, b1 fine (9-bit calibration I/Q)][afe_gain_td or 0xFF]; empty = read back.
        // Samples also need cat::ANTENNA. A 3-byte form (no gain) is still accepted.
        ty::SET_MONITOR if matches!(p.len(), 0 | 3 | 4) => {
            use crate::diag::antenna::{FINE, HOLD_FIELD, MIN_PERIOD_MS, PERIOD_MS, TD_GAIN};
            if p.len() >= 3 {
                let ms = u16::from_le_bytes([p[0], p[1]]);
                PERIOD_MS.store(if ms == 0 { 0 } else { ms.max(MIN_PERIOD_MS) }, Relaxed);
                HOLD_FIELD.store(p[2] & 1 != 0, Relaxed);
                FINE.store(p[2] & 2 != 0, Relaxed);
                if let Some(&g) = p.get(3).filter(|&&g| g <= 0x0F) {
                    TD_GAIN.store(g, Relaxed);
                }
            }
            let ms = PERIOD_MS.load(Relaxed).to_le_bytes();
            let f = u8::from(HOLD_FIELD.load(Relaxed)) | u8::from(FINE.load(Relaxed)) << 1;
            trace::push_wait(ty::MONITOR_STATE, &[&ms, &[f]]).await;
        }
        // [enabled][wut code][i_diff][q_diff][aaw code][flags: b0 IRQ every measurement, b1 no auto recalibration];
        // empty = read back.
        // Reply adds [active][wakes u32][wakes that found no card u32][full calibrations u32]. Events need cat::WAKE.
        ty::SET_WAKEUP if matches!(p.len(), 0 | 6) => {
            use crate::reader::wake;
            if p.len() == 6 {
                let c = crate::st25r300::WuConfig { period: p[1], i_diff: p[2], q_diff: p[3], aaw: p[4], every: p[5] & 1 != 0, no_recal: p[5] & 2 != 0, keep_cal: false };
                wake::set(p[0] != 0, c);
            }
            let c = wake::config();
            let state = [u8::from(wake::ENABLED.load(Relaxed)), c.period, c.i_diff, c.q_diff, c.aaw, u8::from(c.every) | u8::from(c.no_recal) << 1, u8::from(wake::ACTIVE.load(Relaxed))];
            let n = [&wake::WAKES, &wake::EMPTY_WAKES, &wake::RECALS].map(|a| a.load(Relaxed).to_le_bytes());
            trace::push_wait(ty::WAKEUP_STATE, &[&state, &n[0], &n[1], &n[2]]).await;
        }
        // [enabled]; or [enabled][uid len][uid 7][kind: 0 text, 1 URI][UTF-8 text or whole URI]; empty = read back.
        // Reply: [enabled][uid len][uid 7][kind][sessions u32][APDUs u32][text or URI]. Events need cat::CE.
        ty::SET_CE if p.len() <= 1 || p.len() >= 10 => {
            use crate::reader::emulate::{self as em, Kind, Settings};
            if p.len() >= 10 {
                let uid = &p[2..2 + usize::from(p[1]).min(7)];
                let k = if p[9] == 1 { Kind::Uri } else { Kind::Text };
                match Settings::new(uid, k, &p[10..]) {
                    Ok(s) => em::set(s),
                    Err(why) => return trace::push_wait(ty::ERROR, &[&[kind, 3], why.as_bytes()]).await,
                }
            }
            if let Some(&on) = p.first() {
                em::ENABLED.store(on != 0, Relaxed);
            }
            let s = em::settings();
            let head = [u8::from(em::ENABLED.load(Relaxed)), s.uid_len];
            let n = [&em::SESSIONS, &em::APDUS].map(|a| a.load(Relaxed).to_le_bytes());
            trace::push_wait(ty::CE_STATE, &[&head, &s.uid, &[s.kind as u8], &n[0], &n[1], s.body()]).await;
        }
        ty::SET_TRACE | ty::STREAM_TEST | ty::SET_FAULT | ty::SET_MONITOR | ty::SET_WAKEUP | ty::SET_CE => error(kind, 2).await,
        _ => error(kind, 1).await,
    }
}
