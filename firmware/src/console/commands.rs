//! NFC console commands: drive the ST25R300 by hand (after `poll off`), ISO-DEP sessions and diagnostics.

use core::fmt::Write as _;
use embassy_sync::blocking_mutex::raw::ThreadModeRawMutex;
use embassy_sync::mutex::Mutex;
use heapless::String;

use crate::reader::NFC;
use crate::reader::isodep::{self, IsoDep};
use crate::st25r300::{AGD_OK, Error, OSC_OK, diag, irq, reg};

/// Active ISO-DEP session; locked only while NFC is held, and cleared whenever the card state is reset.
static DEP: Mutex<ThreadModeRawMutex, Option<IsoDep>> = Mutex::new(None);

pub const HELP: &str = "poll on|off      card auto-poll for CCID (on at boot); off frees the RF for the commands below\r\n\
                        init             reset + bring up the ST25R300 (prints IC_ID, STATUS1, regulator)\r\n\
                        status           OPERATION / STATUS1 / IC_ID, set-up check, re-inits\r\n\
                        chipreset        reset the ST25R300 without init (tests auto-recovery)\r\n\
                        field on|off     RF field with collision avoidance\r\n\
                        reqa | wupa      NFC-A short frame, prints ATQA\r\n\
                        uid              WUPA + single-card cascade, prints UID and SAK\r\n\
                        rd <addr> [n]    read registers (hex addr)\r\n\
                        wr <addr> <val>  write a register (hex)\r\n\
                        trd | twr        read / write a test register (hex)\r\n\
                        diagraw <sel> [n] raw TRIGGER_DIAG FIFO bytes\r\n\
                        dump             registers 0x00..0x57\r\n\
                        txtest           send 32 zero bytes: ~2.7 ms of dense OOK pauses for a scope\r\n\
                        rf               supplies and driver current, field off vs on, plus carrier I/Q\r\n\
                        rats             WUPA + select + RATS: opens an ISO-DEP session, prints the ATS\r\n\
                        apdu <hex>       send one APDU in the open session (spaces between bytes allowed)\r\n\
                        getversion       DESFire GetVersion (wrapped 90 60 00 00 00) in the open session\r\n\
                        deselect         S(DESELECT): ends the session, card goes to HALT\r\n\
                        wu [on|off]      low-power card detection between polls; no args = settings and live readings\r\n\
                        wu diff <n> [q]  window half-width in ADC LSBs (I, then Q; one value sets both)\r\n\
                        wu period <code> wake-up timer: 0 12.5 ms, 4 100 ms, 7 200 ms, 0xC 500 ms, 0xE 1 s\r\n\
                        wu avg <code>    auto-average weight: 0 4, 3 32, 5 64, 7 128\r\n\
                        ce [on|off]      card emulation: answer another reader as an NDEF tag; no args = status\r\n\
                        ce uid <hex>     UID to emulate, 4 or 7 bytes\r\n\
                        ce text <words>  the tag holds this text (119 bytes at most)\r\n\
                        ce url <link>    the tag holds this link instead (phones offer to open it)\r\n";

fn hex(s: &str) -> Option<u8> {
    u8::from_str_radix(s.trim_start_matches("0x"), 16).ok()
}

fn err(out: &mut String<512>, e: Error) {
    let _ = write!(out, "error: {:?}\r\n", DebugErr(e));
    if let Error::OscNotReady(s1) = e {
        if s1 & AGD_OK == 0 {
            let _ = out.push_str("agd_ok is low: check the AGD rework (pin 23 caps, GND trace cut)\r\n");
        }
        if s1 & OSC_OK == 0 {
            let _ = out.push_str("osc_ok is low: check the 27.12 MHz crystal and its caps\r\n");
        }
    }
}

struct DebugErr(Error);

impl core::fmt::Debug for DebugErr {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Error::WrongId(v) => write!(f, "WrongId({v:#04x}), expected 0xB0..0xB7"),
            Error::OscNotReady(s) => write!(f, "OscNotReady(STATUS1 {s:#04x})"),
            Error::Timeout => f.write_str("Timeout"),
            Error::ExternalField => f.write_str("ExternalField (another reader's field is present)"),
            Error::NoResponse => f.write_str("NoResponse (no card)"),
            Error::Collision { byte, bit } => write!(f, "Collision at byte {byte} bit {bit}"),
            Error::Rx(s) => write!(f, "Rx(STATUS_STATIC3 {s:#04x})"),
            Error::BufferTooSmall => f.write_str("BufferTooSmall"),
        }
    }
}

/// `raw` is everything after the command word, for arguments with spaces.
pub async fn run(cmd: &str, args: &[&str], raw: &str, out: &mut String<512>) {
    let mut guard = NFC.lock().await;
    let Some(chip) = guard.as_mut() else {
        let _ = out.push_str("NFC task not ready yet\r\n");
        return;
    };
    if cmd == "poll" {
        match args {
            [s @ ("on" | "off")] => {
                crate::reader::POLLING.store(*s == "on", core::sync::atomic::Ordering::Relaxed);
                if *s == "off" {
                    let _ = chip.wu_stop().await;
                    chip.field_off().await;
                }
                let _ = write!(out, "auto-poll {s}\r\n");
            }
            _ => {
                let on = crate::reader::POLLING.load(core::sync::atomic::Ordering::Relaxed);
                let _ = write!(out, "auto-poll is {}\r\n", if on { "on" } else { "off" });
            }
        }
        return;
    }
    // Only the register peeks may run while CCID owns the RF.
    if crate::reader::POLLING.load(core::sync::atomic::Ordering::Relaxed) && !matches!(cmd, "status" | "rd" | "dump" | "wu" | "ce" | "chipreset") {
        let _ = out.push_str("auto-poll is on (CCID owns the reader): run 'poll off' first\r\n");
        return;
    }
    let mut dep = DEP.lock().await;
    // Anything that resets or re-polls the card ends the ISO-DEP session.
    if matches!(cmd, "init" | "field" | "reqa" | "wupa" | "uid" | "rats" | "txtest" | "rf" | "diagraw") {
        *dep = None;
    }
    match (cmd, args) {
        ("wu", _) => wu(chip, args, out).await,
        ("ce", _) => ce(chip, args, raw, out).await,
        ("init", _) => match chip.init().await {
            Ok(i) => {
                let _ = write!(out, "IC_ID {:#04x} STATUS1 {:#04x} regc {:#04x}\r\n", i.ic_id, i.status1, i.regc);
            }
            Err(e) => err(out, e),
        },
        ("status", _) => {
            let (o, s, id) = (chip.read_reg(reg::OPERATION).await, chip.read_reg(reg::STATUS1).await, chip.read_reg(reg::IC_ID).await);
            let _ = write!(out, "OPERATION {o:#04x} STATUS1 {s:#04x} (osc_ok {} agd_ok {}) IC_ID {id:#04x}\r\n", s & OSC_OK != 0, s & AGD_OK != 0);
            let healthy = chip.healthy().await;
            let n = crate::reader::REINITS.load(core::sync::atomic::Ordering::Relaxed);
            let _ = write!(out, "chip set up: {}, re-inits since boot: {n}\r\n", if healthy { "yes" } else { "no (the poll loop re-inits it)" });
        }
        ("chipreset", _) => {
            chip.reset_pulse().await;
            let _ = out.push_str("ST25R300 reset without init; the poll loop should notice within about 2 s\r\n");
        }
        ("field", ["on"]) => match chip.field_on().await {
            Ok(()) => {
                chip.nfca_mode().await;
                let _ = out.push_str("field on, NFC-A 106\r\n");
            }
            Err(e) => err(out, e),
        },
        ("field", ["off"]) => {
            chip.field_off().await;
            let _ = out.push_str("field off\r\n");
        }
        ("reqa" | "wupa", _) => {
            if !chip.field_is_on().await {
                let _ = out.push_str("field is off: run 'field on' first\r\n");
                return;
            }
            match chip.short_frame(if cmd == "reqa" { 0x26 } else { 0x52 }).await {
                Ok(a) => {
                    let _ = write!(out, "ATQA {:02x} {:02x}\r\n", a[0], a[1]);
                }
                Err(e) => {
                    err(out, e);
                    irq_trail(out, chip.seen);
                }
            }
        }
        ("uid", _) => {
            if !chip.field_is_on().await {
                let _ = out.push_str("field is off: run 'field on' first\r\n");
                return;
            }
            let r = match chip.short_frame(0x52).await {
                Ok(_) => {
                    let mut uid = [0u8; 10];
                    chip.select_single(&mut uid).await.map(|(n, sak)| (uid, n, sak))
                }
                Err(e) => Err(e),
            };
            match r {
                Ok((uid, n, sak)) => {
                    let _ = out.push_str("UID");
                    for b in &uid[..n] {
                        let _ = write!(out, " {b:02x}");
                    }
                    let _ = write!(out, "  SAK {sak:02x}\r\n");
                }
                Err(e) => {
                    err(out, e);
                    irq_trail(out, chip.seen);
                }
            }
        }
        ("txtest", _) => {
            if !chip.field_is_on().await {
                let _ = out.push_str("field is off: run 'field on' first\r\n");
                return;
            }
            // Modified Miller: all-zero data puts a pause at every bit start (every 9.4 us).
            let mut rx = [0u8; 4];
            let r = chip.transceive(&[0u8; 32], 32 * 8, true, false, &mut rx).await;
            let _ = write!(out, "txtest done ({})\r\n", if r.is_ok() { "unexpected reply" } else { "no reply, as expected" });
            irq_trail(out, chip.seen);
        }
        ("diagraw", _) => {
            let Some(sel) = args.first().and_then(|a| u8::from_str_radix(a, 16).ok()) else {
                let _ = out.push_str("usage: diagraw <selector hex> [count]\r\n");
                return;
            };
            // `count` copies queued in one trigger, so later ones show settling.
            let count = args.get(1).and_then(|a| a.parse::<usize>().ok()).unwrap_or(4).clamp(1, 12);
            let sels = [sel; 12];
            let mut res = [0u8; 48];
            match chip.diag_list(&sels[..count], &mut res).await {
                Ok(n) => {
                    let _ = write!(out, "n={n}\r\n");
                    for g in res[..n.min(48)].chunks(4) {
                        let v = (u16::from(g[1]) << 8 | u16::from(*g.get(2).unwrap_or(&0))) & 0x1FF;
                        let _ = write!(out, "{:02x?} -> {:03x}\r\n", g, v);
                    }
                }
                Err(_) => {
                    let _ = out.push_str("no I_dct\r\n");
                }
            }
        }
        ("rf", _) => {
            let was_on = chip.field_is_on().await;
            if was_on {
                chip.field_off().await;
            }
            // (name, selector, scale in 0.1 units per LSB, unit)
            const SELS: [(&str, u8, u32, &str); 8] = [
                ("I_VDD_DR", diag::I_VDD_DR, 32, "mA"), ("VDD_TX", diag::VDD_TX, 117, "mV"),
                ("VDD_DR", diag::VDD_DR, 117, "mV"), ("VDD", diag::VDD, 117, "mV"),
                ("VDD_IO", diag::VDD_IO, 117, "mV"), ("VDD_A", diag::VDD_A, 59, "mV"), // DS table says 11.7; 5.9 matches 3.0 V nominal on hardware
                ("VDD_D", diag::VDD_D, 59, "mV"), ("AGD", diag::AGD, 59, "mV"),
            ];
            let mut off = [Err(Error::Timeout); 8];
            for (i, s) in SELS.iter().enumerate() {
                off[i] = chip.diag_measure(s.1).await;
            }
            if let Err(e) = chip.field_on().await {
                err(out, e);
                return;
            }
            let d1_before = chip.read_reg(reg::ANA_DISPLAY1).await;
            let adj = chip.adjust_regulators().await;
            let mut on = [Err(Error::Timeout); 8];
            for (i, s) in SELS.iter().enumerate() {
                on[i] = chip.diag_measure(s.1).await;
            }
            let iq_adc = chip.measure_iq_adc().await;
            let iq_cal = chip.measure_iq().await;
            let (t02, d2) = (chip.test_reg(0x02).await, chip.read_reg(reg::ANA_DISPLAY2).await);
            if !was_on {
                chip.field_off().await;
            }
            let cell = |out: &mut String<512>, r: &Result<crate::st25r300::DiagRaw, Error>, s: &(&str, u8, u32, &str)| {
                let _ = match r {
                    Ok(d) => match d.code(s.1) {
                        Some(c) => write!(out, " {:>6} {} ({:03x})", u32::from(c) * s.2 / 10, s.3, c),
                        None => write!(out, " bad n={} {:02x}{:02x}{:02x}", d.n, d.b[0], d.b[1], d.b[2]),
                    },
                    Err(_) => write!(out, " {:>16}", "no I_dct"),
                };
            };
            let _ = out.push_str("          field off         field on\r\n");
            for (i, s) in SELS.iter().enumerate() {
                let _ = write!(out, "{:<8}", s.0);
                cell(out, &off[i], s);
                cell(out, &on[i], s);
                let _ = out.push_str("\r\n");
            }
            let _ = write!(out, "regc {:#04x} -> ", d1_before & 0x7F);
            let _ = match adj {
                Ok(d1) => write!(out, "{:#04x} after adjust, i_lim {}\r\n", d1 & 0x7F, d1 >> 7),
                Err(_) => write!(out, "adjust: no I_dct\r\n"),
            };
            let _ = match iq_adc {
                Ok((i, q)) => write!(out, "I/Q adc {i} {q}"),
                Err(_) => write!(out, "I/Q adc: no I_dct"),
            };
            let _ = match iq_cal {
                Ok((i, q)) => write!(out, ", cal {i} {q}"),
                Err(_) => write!(out, ", cal: no I_dct"),
            };
            let _ = write!(out, ", afe_gain {} test02 {:#04x}\r\n", d2 & 0x0F, t02);
        }
        ("rats", _) => {
            if !chip.field_is_on().await {
                let _ = out.push_str("field is off: run 'field on' first\r\n");
                return;
            }
            // A card left in READY ignores one WUPA and drops to IDLE, so try twice.
            let atqa = match chip.short_frame(0x52).await {
                Err(Error::NoResponse) => chip.short_frame(0x52).await,
                r => r,
            };
            let mut uid = [0u8; 10];
            let sel = match atqa {
                Ok(_) => chip.select_single(&mut uid).await,
                Err(e) => Err(e),
            };
            let sak = match sel {
                Ok((_, sak)) => sak,
                Err(e) => {
                    err(out, e);
                    irq_trail(out, chip.seen);
                    return;
                }
            };
            if sak & 0x20 == 0 {
                let _ = write!(out, "SAK {sak:02x}: card does not support ISO 14443-4\r\n");
                return;
            }
            match IsoDep::activate(chip).await {
                Ok(d) => {
                    let _ = out.push_str("ATS");
                    hex_out(out, &d.ats[..d.ats_len]);
                    let _ = write!(out, "\r\nFSC {} bytes, FWI {} (FWT {} us), SFGI {}\r\n", d.fsc, d.fwi, d.fwt_us(), d.sfgi);
                    *dep = Some(d);
                }
                Err(e) => dep_err(out, e, chip.seen),
            }
        }
        ("apdu", _) => {
            let Some(d) = dep.as_mut() else {
                let _ = out.push_str("no ISO-DEP session: run 'rats' first\r\n");
                return;
            };
            let mut apdu = [0u8; 120];
            let Some(n) = parse_hex(args, &mut apdu) else {
                let _ = out.push_str("usage: apdu <hex bytes>, up to 120 bytes\r\n");
                return;
            };
            let mut resp = [0u8; 512];
            match d.exchange(chip, &apdu[..n], &mut resp).await {
                Ok(m) => {
                    let _ = write!(out, "<- {m} bytes:");
                    hex_out(out, &resp[..m.min(150)]);
                    let _ = out.push_str(if m > 150 { " ...\r\n" } else { "\r\n" });
                }
                Err(e) => {
                    dep_err(out, e, chip.seen);
                    *dep = None;
                }
            }
        }
        ("getversion", _) => {
            let Some(d) = dep.as_mut() else {
                let _ = out.push_str("no ISO-DEP session: run 'rats' first\r\n");
                return;
            };
            // Three frames of 7 + 7 + 14 bytes; 91 AF means more data, 91 00 means done.
            let mut info = [0u8; 28];
            let mut got = 0;
            let mut cmd = [0x90, 0x60, 0x00, 0x00, 0x00];
            loop {
                let mut resp = [0u8; 64];
                let m = match d.exchange(chip, &cmd, &mut resp).await {
                    Ok(m) if m >= 2 => m,
                    Ok(_) => {
                        let _ = out.push_str("error: response shorter than a status word\r\n");
                        *dep = None;
                        return;
                    }
                    Err(e) => {
                        dep_err(out, e, chip.seen);
                        *dep = None;
                        return;
                    }
                };
                let (data, sw) = resp[..m].split_at(m - 2);
                let take = data.len().min(info.len() - got);
                info[got..got + take].copy_from_slice(&data[..take]);
                got += take;
                match sw {
                    [0x91, 0xAF] => cmd = [0x90, 0xAF, 0x00, 0x00, 0x00],
                    [0x91, 0x00] => break,
                    _ => {
                        let _ = write!(out, "status {:02x} {:02x} after {got} bytes\r\n", sw[0], sw[1]);
                        return;
                    }
                }
            }
            if got < 28 {
                let _ = write!(out, "only {got} bytes:");
                hex_out(out, &info[..got]);
                let _ = out.push_str("\r\n");
                return;
            }
            let part = |out: &mut String<512>, name: &str, v: &[u8]| {
                let _ = write!(
                    out,
                    "{name}: vendor {:02x} type {:02x}.{:02x} version {}.{} storage {:02x} ({}{} bytes) protocol {:02x}\r\n",
                    v[0], v[1], v[2], v[3], v[4], v[5], storage(v[5]), if v[5] & 1 != 0 { "+" } else { "" }, v[6]
                );
            };
            part(out, "hardware", &info[0..7]);
            part(out, "software", &info[7..14]);
            let _ = out.push_str("UID");
            hex_out(out, &info[14..21]);
            let _ = out.push_str("  batch");
            hex_out(out, &info[21..26]);
            let _ = write!(out, "  made week {:02x} of 20{:02x}\r\n", info[26], info[27]);
        }
        ("deselect", _) => {
            let Some(d) = dep.as_mut() else {
                let _ = out.push_str("no ISO-DEP session\r\n");
                return;
            };
            match d.deselect(chip).await {
                Ok(()) => {
                    let _ = out.push_str("deselected\r\n");
                }
                Err(e) => dep_err(out, e, chip.seen),
            }
            *dep = None;
        }
        ("rd", [a, rest @ ..]) => {
            let (Some(a), n) = (hex(a), rest.first().and_then(|n| n.parse::<usize>().ok()).unwrap_or(1).min(16)) else {
                let _ = out.push_str("usage: rd <hex addr> [count]\r\n");
                return;
            };
            let mut buf = [0u8; 16];
            chip.read_regs(a, &mut buf[..n]).await;
            let _ = write!(out, "{a:02x}:");
            for b in &buf[..n] {
                let _ = write!(out, " {b:02x}");
            }
            let _ = out.push_str("\r\n");
        }
        ("wr", [a, v]) => match (hex(a), hex(v)) {
            (Some(a), Some(v)) => {
                chip.write_reg(a, v).await;
                let _ = write!(out, "{a:02x} <- {v:02x}\r\n");
            }
            _ => {
                let _ = out.push_str("usage: wr <hex addr> <hex val>\r\n");
            }
        },
        ("trd", [a]) => match hex(a) {
            Some(a) => {
                let v = chip.test_reg(a).await;
                let _ = write!(out, "test {a:02x}: {v:02x}\r\n");
            }
            None => {
                let _ = out.push_str("usage: trd <hex addr>\r\n");
            }
        },
        ("twr", [a, v]) => match (hex(a), hex(v)) {
            (Some(a), Some(v)) => {
                chip.set_test_reg(a, v).await;
                let _ = write!(out, "test {a:02x} <- {v:02x}\r\n");
            }
            _ => {
                let _ = out.push_str("usage: twr <hex addr> <hex val>\r\n");
            }
        },
        ("dump", _) => {
            let mut buf = [0u8; reg::LAST as usize + 1];
            // IRQ status (0x3C..0x3E) clears on read, so skip it to keep pending events intact
            chip.read_regs(0x00, &mut buf[..0x3C]).await;
            chip.read_regs(0x3F, &mut buf[0x3F..]).await;
            for (i, row) in buf.chunks(16).enumerate() {
                let _ = write!(out, "{:02x}:", i * 16);
                for (j, b) in row.iter().enumerate() {
                    let a = i * 16 + j;
                    if (0x3C..=0x3E).contains(&a) {
                        let _ = out.push_str(" --");
                    } else {
                        let _ = write!(out, " {b:02x}");
                    }
                }
                let _ = out.push_str("\r\n");
            }
        }
        _ => {
            let _ = out.push_str("unknown command, try 'help'\r\n");
        }
    }
}

fn hex_out(out: &mut String<512>, b: &[u8]) {
    for b in b {
        let _ = write!(out, " {b:02x}");
    }
}

/// Hex bytes from the arguments, which may be split by spaces anywhere between bytes.
fn parse_hex(args: &[&str], buf: &mut [u8]) -> Option<usize> {
    let mut n = 0;
    for a in args {
        let a = a.as_bytes();
        if a.len() % 2 != 0 {
            return None;
        }
        for pair in a.chunks(2) {
            let s = core::str::from_utf8(pair).ok()?;
            *buf.get_mut(n)? = u8::from_str_radix(s, 16).ok()?;
            n += 1;
        }
    }
    (n > 0).then_some(n)
}

/// DESFire storage code: 2^(s >> 1) bytes, and b0 set means "between that and the next power of two".
fn storage(s: u8) -> u32 {
    1u32.checked_shl(u32::from(s >> 1)).unwrap_or(0)
}

fn dep_err(out: &mut String<512>, e: isodep::Error, seen: u32) {
    match e {
        isodep::Error::Chip(c) => {
            err(out, c);
            irq_trail(out, seen);
        }
        isodep::Error::Protocol(m) => {
            let _ = write!(out, "ISO-DEP protocol error: {m}\r\n");
        }
        isodep::Error::Overflow => {
            let _ = out.push_str("response too large for the buffer\r\n");
        }
    }
}

/// Names of the IRQs collected during the last transceive.
fn irq_trail(out: &mut String<512>, seen: u32) {
    let names = [(irq::TXE, "TXE"), (irq::RXS, "RXS"), (irq::RXE, "RXE"), (irq::RX_ERR, "RX_ERR"), (irq::COL, "COL"), (irq::NRE, "NRE"), (irq::WL, "WL"), (irq::RXE_CEA, "RXE_CEA")];
    let _ = write!(out, "irqs seen ({seen:#08x}):");
    for (b, n) in names {
        if seen & b != 0 {
            let _ = write!(out, " {n}");
        }
    }
    let _ = out.push_str("\r\n");
}

async fn wu(chip: &mut crate::st25r300::St25r300, args: &[&str], out: &mut String<512>) {
    use crate::reader::wake;
    use core::sync::atomic::Ordering::Relaxed;
    let num = |s: &str| if let Some(h) = s.strip_prefix("0x") { u8::from_str_radix(h, 16).ok() } else { s.parse::<u8>().ok() };
    let mut c = wake::config();
    let mut en = wake::ENABLED.load(Relaxed);
    match args {
        [] => {}
        ["on"] => en = true,
        ["off"] => en = false,
        ["diff", n] if num(n).is_some() => (c.i_diff, c.q_diff) = (num(n).unwrap(), num(n).unwrap()),
        ["diff", i, q] if num(i).is_some() && num(q).is_some() => (c.i_diff, c.q_diff) = (num(i).unwrap(), num(q).unwrap()),
        ["period", n] if num(n).is_some_and(|v| v <= 0x0F) => c.period = num(n).unwrap(),
        ["avg", n] if num(n).is_some_and(|v| v <= 7) => c.aaw = num(n).unwrap(),
        _ => {
            let _ = out.push_str("usage: wu [on|off] | wu diff <n> [q] | wu period <0-15> | wu avg <0-7>\r\n");
            return;
        }
    }
    if !args.is_empty() {
        wake::set(en, c);
    }
    let _ = write!(
        out,
        "wake-up {} ({}): period code {:#x}, diff I {} Q {}, avg code {}; wakes {} ({} found no card), {} full calibrations\r\n",
        if en { "on" } else { "off" },
        if wake::ACTIVE.load(Relaxed) { "chip asleep" } else { "chip awake" },
        c.period, c.i_diff, c.q_diff, c.aaw,
        wake::WAKES.load(Relaxed), wake::EMPTY_WAKES.load(Relaxed), wake::RECALS.load(Relaxed),
    );
    if chip.wu_active() {
        let r = chip.wu_peek().await;
        let _ = write!(out, "I adc {} ref {}, Q adc {} ref {}, status {:#04x}\r\n", r.i_adc, r.i_ref, r.q_adc, r.q_ref, r.status);
    }
}

async fn ce(chip: &mut crate::st25r300::St25r300, args: &[&str], raw: &str, out: &mut String<512>) {
    use crate::reader::emulate::{self as em, Kind, Settings};
    use core::sync::atomic::Ordering::Relaxed;
    let cur = em::settings();
    let rest = |word: &str| raw[word.len()..].trim_start_matches(|c: char| c.is_ascii_whitespace());
    let new = match args {
        [] => None,
        ["on"] => {
            em::ENABLED.store(true, Relaxed);
            None
        }
        ["off"] => {
            em::ENABLED.store(false, Relaxed);
            None
        }
        ["uid", h @ ..] => {
            let mut b = [0u8; 7];
            Some(match parse_hex(h, &mut b) {
                Some(n) => Settings::new(&b[..n], cur.kind, cur.body()),
                None => Err("UID must be 4 or 7 hex bytes"),
            })
        }
        ["text", ..] => Some(Settings::new(cur.uid(), Kind::Text, rest("text").as_bytes())),
        ["url" | "link", ..] if args.len() == 2 => Some(Settings::new(cur.uid(), Kind::Uri, args[1].as_bytes())),
        _ => {
            let _ = out.push_str("usage: ce [on|off] | ce uid <8 or 14 hex> | ce text <words> | ce url <link>\r\n");
            return;
        }
    };
    match new {
        Some(Ok(s)) => em::set(s),
        Some(Err(e)) => {
            let _ = write!(out, "not changed: {e}\r\n");
            return;
        }
        None => {}
    }
    let s = em::settings();
    let on = em::ENABLED.load(Relaxed);
    let _ = write!(out, "card emulation {}: UID ", if on { "on" } else { "off" });
    for b in s.uid() {
        let _ = write!(out, "{b:02x}");
    }
    let body = core::str::from_utf8(s.body()).unwrap_or("?");
    let _ = write!(out, ", {} \"{}\", {} sessions, {} APDUs", if s.kind == Kind::Text { "text" } else { "link" }, body, em::SESSIONS.load(Relaxed), em::APDUS.load(Relaxed));
    if chip.ce_active() {
        let s = chip.ce_state().await;
        let s1 = chip.read_reg(crate::st25r300::reg::STATUS1).await;
        let _ = write!(out, "; state {} ({:#x}), external field {}, IRQs seen {:#08x}", crate::st25r300::ce_state::name(s), s, if s1 & 0x02 != 0 { "yes" } else { "no" }, chip.seen);
    }
    let _ = out.push_str("\r\n");
}
