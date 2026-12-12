//! S01 spike: prototype of `bluewatch-hci` (docs/p0/s01.md, plan §4).
//!
//! Takes one controller away from the kernel/bluetoothd through the HCI user channel, runs a
//! passive LE scan (legacy or extended), never sends `Write_Scan_Enable`, checks
//! `Read_Scan_Enable == 0x00` at start and every 60 s, and writes every H4 frame in both
//! directions to pcapng `LINKTYPE_BLUETOOTH_HCI_H4_WITH_PHDR` (201).
//!
//! Usage: s01-hci-userchannel --list | s01-hci-userchannel <hci-index | usb:VID:PID[:SERIAL]> <out.pcapng> [seconds] [--legacy] [--coded] [--stats=SECS] [--usb-reset]
//! Needs CAP_NET_ADMIN (run with sudo for the spike).
//!
//! Throwaway code: std + libc only, errors are strings, no tests.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const AF_BLUETOOTH: libc::c_int = 31;
const BTPROTO_HCI: libc::c_int = 1;
const HCI_CHANNEL_USER: u16 = 1;
const HCI_CHANNEL_CONTROL: u16 = 3;
const HCI_DEV_NONE: u16 = 0xffff;

const H4_CMD: u8 = 0x01;
const H4_EVT: u8 = 0x04;
const EVT_CMD_COMPLETE: u8 = 0x0e;
const EVT_CMD_STATUS: u8 = 0x0f;
const EVT_LE_META: u8 = 0x3e;
const LE_ADV_REPORT: u8 = 0x02;
const LE_EXT_ADV_REPORT: u8 = 0x0d;

const OP_SET_EVENT_MASK: u16 = 0x0c01;
const OP_RESET: u16 = 0x0c03;
const OP_READ_SCAN_ENABLE: u16 = 0x0c19;
const OP_READ_LOCAL_VERSION: u16 = 0x1001;
const OP_READ_LOCAL_COMMANDS: u16 = 0x1002;
const OP_LE_SET_EVENT_MASK: u16 = 0x2001;
const OP_LE_READ_FEATURES: u16 = 0x2003;
const OP_LE_SET_SCAN_PARAMS: u16 = 0x200b;
const OP_LE_SET_SCAN_ENABLE: u16 = 0x200c;
const OP_LE_SET_EXT_SCAN_PARAMS: u16 = 0x2041;
const OP_LE_SET_EXT_SCAN_ENABLE: u16 = 0x2042;

const MGMT_OP_READ_INDEX_LIST: u16 = 0x0003;
const MGMT_OP_SET_POWERED: u16 = 0x0005;
const MGMT_EV_CMD_COMPLETE: u16 = 0x0001;
const MGMT_EV_CMD_STATUS: u16 = 0x0002;

/// Scan interval and window, 0.625 ms units: 60 ms, 100 % duty cycle.
const SCAN_INTERVAL: u16 = 0x0060;
const SCAN_WINDOW: u16 = 0x0060;
const SCAN_ENABLE_CHECK: Duration = Duration::from_secs(60);
/// How long a freshly taken controller gets to answer `HCI_Reset` before it is rebound.
const RESET_TIMEOUT: Duration = Duration::from_millis(100);

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

type Res<T> = Result<T, String>;

fn log(msg: &str) {
    let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    eprintln!("[{}.{:03}] {msg}", t.as_secs(), t.subsec_millis());
}

fn errno(what: &str) -> String {
    format!("{what}: {}", std::io::Error::last_os_error())
}

#[repr(C)]
struct SockaddrHci {
    family: libc::sa_family_t,
    dev: u16,
    channel: u16,
}

fn hci_socket() -> Res<OwnedFd> {
    // SAFETY: plain socket(2) call; the returned fd is checked and owned exactly once.
    let fd = unsafe { libc::socket(AF_BLUETOOTH, libc::SOCK_RAW | libc::SOCK_CLOEXEC, BTPROTO_HCI) };
    if fd < 0 {
        return Err(errno("socket(AF_BLUETOOTH)"));
    }
    // SAFETY: fd is a fresh, valid descriptor not owned elsewhere.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn hci_bind(fd: &OwnedFd, dev: u16, channel: u16) -> std::io::Result<()> {
    let addr = SockaddrHci { family: AF_BLUETOOTH as libc::sa_family_t, dev, channel };
    // SAFETY: addr is a valid sockaddr_hci for the duration of the call; size matches.
    let rc = unsafe {
        libc::bind(
            fd.as_raw_fd(),
            (&addr as *const SockaddrHci).cast(),
            std::mem::size_of::<SockaddrHci>() as libc::socklen_t,
        )
    };
    if rc < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
}

/// Waits up to `timeout` for the fd to be readable, then reads one packet.
fn read_packet(fd: &OwnedFd, timeout: Duration) -> Res<Option<Vec<u8>>> {
    let mut pfd = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    let ms = libc::c_int::try_from(timeout.as_millis()).unwrap_or(libc::c_int::MAX);
    // SAFETY: pfd is a valid pollfd array of length 1.
    let rc = unsafe { libc::poll(&mut pfd, 1, ms) };
    if rc < 0 {
        let e = std::io::Error::last_os_error();
        return if e.kind() == std::io::ErrorKind::Interrupted { Ok(None) } else { Err(format!("poll: {e}")) };
    }
    if rc == 0 {
        return Ok(None);
    }
    let mut buf = vec![0u8; 1024];
    // SAFETY: buf is valid for buf.len() bytes.
    let n = unsafe { libc::read(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
    if n < 0 {
        return Err(errno("read"));
    }
    buf.truncate(usize::try_from(n).unwrap_or(0));
    Ok(Some(buf))
}

fn write_all(fd: &OwnedFd, data: &[u8]) -> Res<()> {
    // SAFETY: data is valid for data.len() bytes.
    let n = unsafe { libc::write(fd.as_raw_fd(), data.as_ptr().cast(), data.len()) };
    if usize::try_from(n).ok() != Some(data.len()) {
        return Err(errno("write"));
    }
    Ok(())
}

// ---------- mgmt (control channel) ----------

struct Mgmt {
    fd: OwnedFd,
}

impl Mgmt {
    fn open() -> Res<Self> {
        let fd = hci_socket()?;
        hci_bind(&fd, HCI_DEV_NONE, HCI_CHANNEL_CONTROL).map_err(|e| format!("bind mgmt: {e}"))?;
        Ok(Self { fd })
    }

    /// Sends a mgmt command and returns (status, return params) from its Command Complete/Status.
    fn cmd(&self, opcode: u16, index: u16, params: &[u8]) -> Res<(u8, Vec<u8>)> {
        let mut pkt = Vec::with_capacity(6 + params.len());
        pkt.extend_from_slice(&opcode.to_le_bytes());
        pkt.extend_from_slice(&index.to_le_bytes());
        pkt.extend_from_slice(&u16::try_from(params.len()).map_err(|_| "params too long")?.to_le_bytes());
        pkt.extend_from_slice(params);
        write_all(&self.fd, &pkt)?;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            let Some(p) = read_packet(&self.fd, Duration::from_millis(200))? else { continue };
            let (Some(ev), Some(op), Some(st)) = (le16(&p, 0), le16(&p, 6), p.get(8)) else { continue };
            if (ev == MGMT_EV_CMD_COMPLETE || ev == MGMT_EV_CMD_STATUS) && op == opcode {
                return Ok((*st, p.get(9..).unwrap_or_default().to_vec()));
            }
        }
        Err(format!("mgmt opcode {opcode:#06x}: no reply"))
    }

    fn index_list(&self) -> Res<Vec<u16>> {
        let (st, rp) = self.cmd(MGMT_OP_READ_INDEX_LIST, HCI_DEV_NONE, &[])?;
        if st != 0 {
            return Err(format!("read index list: status {st:#04x}"));
        }
        let n = usize::from(le16(&rp, 0).unwrap_or(0));
        Ok((0..n).filter_map(|i| le16(&rp, 2 + 2 * i)).collect())
    }
}

fn le16(b: &[u8], at: usize) -> Option<u16> {
    let s = b.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([*s.first()?, *s.get(1)?]))
}

// ---------- pcapng ----------

struct Pcap {
    w: BufWriter<File>,
}

impl Pcap {
    fn create(path: &str) -> Res<Self> {
        let f = File::create(path).map_err(|e| format!("create {path}: {e}"))?;
        let mut p = Self { w: BufWriter::new(f) };
        // Section Header Block.
        let mut shb = Vec::new();
        shb.extend_from_slice(&0x0A0D_0D0Au32.to_le_bytes());
        shb.extend_from_slice(&28u32.to_le_bytes());
        shb.extend_from_slice(&0x1A2B_3C4Du32.to_le_bytes());
        shb.extend_from_slice(&1u16.to_le_bytes());
        shb.extend_from_slice(&0u16.to_le_bytes());
        shb.extend_from_slice(&(-1i64).to_le_bytes());
        shb.extend_from_slice(&28u32.to_le_bytes());
        // Interface Description Block: LINKTYPE_BLUETOOTH_HCI_H4_WITH_PHDR, snaplen 0.
        let mut idb = Vec::new();
        idb.extend_from_slice(&1u32.to_le_bytes());
        idb.extend_from_slice(&20u32.to_le_bytes());
        idb.extend_from_slice(&201u16.to_le_bytes());
        idb.extend_from_slice(&0u16.to_le_bytes());
        idb.extend_from_slice(&0u32.to_le_bytes());
        idb.extend_from_slice(&20u32.to_le_bytes());
        p.w.write_all(&shb).and_then(|()| p.w.write_all(&idb)).map_err(|e| format!("pcap header: {e}"))?;
        Ok(p)
    }

    /// `received`: controller → host. The 4-byte direction header is big-endian (0 sent, 1 received).
    fn frame(&mut self, received: bool, h4: &[u8]) -> Res<()> {
        let mut data = Vec::with_capacity(4 + h4.len());
        data.extend_from_slice(&u32::from(received).to_be_bytes());
        data.extend_from_slice(h4);
        let cap = u32::try_from(data.len()).map_err(|_| "frame too long")?;
        let pad = (4 - data.len() % 4) % 4;
        let total = 32 + data.len() + pad;
        let us = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_micros();
        let us = u64::try_from(us).unwrap_or(u64::MAX);
        let mut b = Vec::with_capacity(total);
        b.extend_from_slice(&6u32.to_le_bytes());
        b.extend_from_slice(&u32::try_from(total).map_err(|_| "block too long")?.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&((us >> 32) as u32).to_le_bytes());
        b.extend_from_slice(&(us as u32).to_le_bytes());
        b.extend_from_slice(&cap.to_le_bytes());
        b.extend_from_slice(&cap.to_le_bytes());
        b.extend_from_slice(&data);
        b.resize(b.len() + pad, 0);
        b.extend_from_slice(&u32::try_from(total).map_err(|_| "block too long")?.to_le_bytes());
        self.w.write_all(&b).map_err(|e| format!("pcap write: {e}"))
    }

    fn flush(&mut self) -> Res<()> {
        self.w.flush().map_err(|e| format!("pcap flush: {e}"))
    }
}

// ---------- HCI user channel ----------

#[derive(Default)]
struct Stats {
    events: u64,
    adv_reports: u64,
    ext_adv_reports: u64,
    /// Reports flagged as scan responses. A passive scan must never produce any.
    scan_responses: u64,
}

struct Hci {
    fd: OwnedFd,
    pcap: Pcap,
    stats: Stats,
}

impl Hci {
    fn send(&mut self, opcode: u16, params: &[u8]) -> Res<()> {
        let mut pkt = vec![H4_CMD];
        pkt.extend_from_slice(&opcode.to_le_bytes());
        pkt.push(u8::try_from(params.len()).map_err(|_| "params too long")?);
        pkt.extend_from_slice(params);
        self.pcap.frame(false, &pkt)?;
        write_all(&self.fd, &pkt)
    }

    /// Sends a command and waits for its Command Complete; returns the return parameters
    /// (status first). Fails on a non-zero status.
    fn cmd(&mut self, name: &str, opcode: u16, params: &[u8]) -> Res<Vec<u8>> {
        self.cmd_t(name, opcode, params, Duration::from_secs(5))
    }

    /// Like `cmd`, with an explicit timeout. On timeout the error says how many frames
    /// (and how many LE Meta events) arrived while waiting.
    fn cmd_t(&mut self, name: &str, opcode: u16, params: &[u8], timeout: Duration) -> Res<Vec<u8>> {
        self.send(opcode, params)?;
        let deadline = Instant::now() + timeout;
        let (mut seen, mut le) = (0u32, 0u32);
        while Instant::now() < deadline {
            let Some(p) = read_packet(&self.fd, Duration::from_millis(50))? else { continue };
            self.pcap.frame(true, &p)?;
            seen = seen.saturating_add(1);
            if p.get(1) == Some(&EVT_LE_META) {
                le = le.saturating_add(1);
            }
            match (p.first(), p.get(1)) {
                (Some(&H4_EVT), Some(&EVT_CMD_COMPLETE)) if le16(&p, 4) == Some(opcode) => {
                    let rp = p.get(6..).unwrap_or_default().to_vec();
                    return match rp.first() {
                        Some(0) => Ok(rp),
                        Some(st) => Err(format!("{name}: status {st:#04x}")),
                        None => Err(format!("{name}: empty Command Complete")),
                    };
                }
                (Some(&H4_EVT), Some(&EVT_CMD_STATUS)) if le16(&p, 5) == Some(opcode) => {
                    let st = p.get(3).copied().unwrap_or(0xff);
                    if st != 0 {
                        return Err(format!("{name}: Command Status {st:#04x}"));
                    }
                }
                _ => self.on_packet(&p),
            }
        }
        Err(format!("{name}: no Command Complete within {timeout:?} ({seen} frames meanwhile, {le} LE Meta)"))
    }

    fn on_packet(&mut self, p: &[u8]) {
        if p.first() != Some(&H4_EVT) {
            return;
        }
        self.stats.events = self.stats.events.saturating_add(1);
        if p.get(1) != Some(&EVT_LE_META) {
            return;
        }
        let n = u64::from(p.get(4).copied().unwrap_or(0));
        match p.get(3) {
            Some(&LE_ADV_REPORT) => {
                self.stats.adv_reports = self.stats.adv_reports.saturating_add(n);
                // First report's event type; SCAN_RSP is 0x04.
                if p.get(5) == Some(&0x04) {
                    self.stats.scan_responses = self.stats.scan_responses.saturating_add(1);
                }
            }
            Some(&LE_EXT_ADV_REPORT) => {
                self.stats.ext_adv_reports = self.stats.ext_adv_reports.saturating_add(n);
                // First report's event type (u16); bit 3 = scan response.
                if le16(p, 5).is_some_and(|t| t & 0x0008 != 0) {
                    self.stats.scan_responses = self.stats.scan_responses.saturating_add(1);
                }
            }
            _ => {}
        }
    }

    fn read_scan_enable(&mut self) -> Res<u8> {
        let rp = self.cmd("Read_Scan_Enable", OP_READ_SCAN_ENABLE, &[])?;
        rp.get(1).copied().ok_or_else(|| "Read_Scan_Enable: short reply".to_string())
    }
}

/// Binds the user channel; on EBUSY powers the controller off through mgmt and retries.
fn take_controller(mgmt: &Mgmt, index: u16) -> Res<OwnedFd> {
    // Time budget, not an attempt count: with AutoEnable=true bluetoothd may be powering the
    // controller on right now, and mgmt answers Set Powered off with Busy (0x0a) until that
    // finishes. Back off from 100 ms to 1 s between attempts.
    const BUDGET: Duration = Duration::from_secs(10);
    let t0 = Instant::now();
    let mut pause = Duration::from_millis(100);
    let mut attempt = 0u32;
    loop {
        attempt = attempt.saturating_add(1);
        let fd = hci_socket()?;
        match hci_bind(&fd, index, HCI_CHANNEL_USER) {
            Ok(()) => {
                log(&format!("user channel bound on hci{index} (attempt {attempt}, {:?})", t0.elapsed()));
                return Ok(fd);
            }
            Err(e) if e.raw_os_error() == Some(libc::EBUSY) => {
                if t0.elapsed() >= BUDGET {
                    return Err(format!("hci{index}: still busy after {attempt} attempts in {:?}", t0.elapsed()));
                }
                let st = match mgmt.cmd(MGMT_OP_SET_POWERED, index, &[0x00]) {
                    Ok((st, _)) => format!("{st:#04x}"),
                    Err(e) => e,
                };
                log(&format!("bind EBUSY (attempt {attempt}): mgmt Set Powered off -> {st}, retry in {pause:?}"));
                std::thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_secs(1));
            }
            Err(e) if e.raw_os_error() == Some(libc::ERFKILL) => {
                return Err(format!("bind user channel hci{index}: ERFKILL, controller is rfkill-blocked"));
            }
            Err(e) => return Err(format!("bind user channel hci{index}: {e}")),
        }
    }
}

/// Waits until mgmt lists the controller (it may still be in setup, e.g. after a re-plug),
/// takes it, verifies mgmt dropped it, and resets it. If the controller does not answer
/// `HCI_Reset` after a successful bind, the socket is closed (the kernel re-registers the
/// controller) and the whole sequence is retried, up to 3 times.
/// Event codes no controller sends: 0x00 and the unassigned range above the last defined
/// event (0x59 as of Core 6.0), except 0xff (vendor specific). Seeing one means the H4 stream
/// is out of frame.
fn impossible_event(ev: u8) -> bool {
    ev == 0x00 || (0x5a..=0xfe).contains(&ev)
}

/// `USBDEVFS_RESET` = `_IO('U', 20)`.
const USBDEVFS_RESET: libc::Ioctl = 0x5514;

/// Recovery alternative to close-and-rebind: reset the dongle's USB port while still holding the
/// user channel, then close it. The kernel unregisters the controller (the driver's shutdown
/// `HCI_Reset` fails at once on a disconnected device instead of timing out), re-probes it and
/// registers it again, possibly under another index; that index is returned.
fn usb_reset_controller(mgmt: &Mgmt, index: u16, fd: OwnedFd) -> Res<u16> {
    let t0 = Instant::now();
    let iface = std::fs::canonicalize(format!("/sys/class/bluetooth/hci{index}/device"))
        .map_err(|e| format!("hci{index}: no sysfs device: {e}"))?;
    let usbdev = iface.parent().ok_or("hci has no parent USB device")?.to_path_buf();
    let read = |f: &str| -> Res<u32> {
        std::fs::read_to_string(usbdev.join(f))
            .map_err(|e| format!("{}: {e}", usbdev.join(f).display()))?
            .trim()
            .parse()
            .map_err(|e| format!("{f}: {e}"))
    };
    let node = format!("/dev/bus/usb/{:03}/{:03}", read("busnum")?, read("devnum")?);
    let c = std::ffi::CString::new(node.clone()).map_err(|e| e.to_string())?;
    // SAFETY: c is a valid NUL-terminated path.
    let ufd = unsafe { libc::open(c.as_ptr(), libc::O_WRONLY | libc::O_CLOEXEC) };
    if ufd < 0 {
        return Err(errno(&format!("open {node}")));
    }
    // SAFETY: ufd is a fresh, valid descriptor not owned elsewhere.
    let ufd = unsafe { OwnedFd::from_raw_fd(ufd) };
    // SAFETY: USBDEVFS_RESET takes no argument; ufd is a usbfs device node.
    let rc = unsafe { libc::ioctl(ufd.as_raw_fd(), USBDEVFS_RESET, 0) };
    if rc < 0 {
        return Err(errno(&format!("USBDEVFS_RESET {node}")));
    }
    drop(ufd);
    drop(fd);
    log(&format!("USB reset of {} ({node}) done in {:?}; waiting for the controller", usbdev.display(), t0.elapsed()));
    // Wait for a controller on this USB port that mgmt lists. sysfs alone is not enough: during
    // re-enumeration a short-lived hciN can appear and vanish again (S01: hci2 registered,
    // failed its setup, and the dongle came back as hci1).
    while t0.elapsed() < Duration::from_secs(15) {
        for n in mgmt.index_list()? {
            let dev = std::fs::canonicalize(format!("/sys/class/bluetooth/hci{n}/device"));
            if dev.is_ok_and(|d| d.starts_with(&usbdev)) {
                log(&format!("controller back as hci{n} after {:?}", t0.elapsed()));
                return Ok(n);
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(format!("{}: no controller 15 s after USB reset", usbdev.display()))
}

fn take_and_reset(mgmt: &Mgmt, index: u16, out: &str, usb_reset: bool) -> Res<(Hci, u16)> {
    let mut index = index;
    let mut pcap = Pcap::create(out)?;
    for round in 1..=5 {
        let t0 = Instant::now();
        loop {
            let list = mgmt.index_list()?;
            if list.contains(&index) {
                log(&format!("mgmt index list before: {list:?} (waited {:?})", t0.elapsed()));
                break;
            }
            if t0.elapsed() > Duration::from_secs(15) {
                return Err(format!("hci{index} not known to mgmt after 15 s (list {list:?})"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let fd = take_controller(mgmt, index)?;
        let after = mgmt.index_list()?;
        log(&format!("mgmt index list after bind: {after:?}"));
        if after.contains(&index) {
            return Err(format!("hci{index} still listed by mgmt after bind"));
        }
        log(&format!("verified: hci{index} removed from mgmt (bluetoothd can no longer see it)"));
        let mut hci = Hci { fd, pcap, stats: Stats::default() };

        // Diagnostic: is the controller still sending events from a previous owner (e.g. a scan
        // left running by a killed helper)?
        let (mut pending, mut pending_le) = (0u32, 0u32);
        // Frame kinds seen: "h4type/event-code" for events, "h4type" otherwise.
        let mut kinds: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();
        let mut bad: Option<u8> = None;
        let drain_end = Instant::now() + Duration::from_millis(200);
        while Instant::now() < drain_end {
            if let Some(p) = read_packet(&hci.fd, Duration::from_millis(20))? {
                hci.pcap.frame(true, &p)?;
                pending = pending.saturating_add(1);
                if p.get(1) == Some(&EVT_LE_META) {
                    pending_le = pending_le.saturating_add(1);
                }
                if let (Some(&H4_EVT), Some(&ev)) = (p.first(), p.get(1))
                    && impossible_event(ev)
                    && bad.is_none()
                {
                    bad = Some(ev);
                }
                let key = match (p.first(), p.get(1)) {
                    (Some(&H4_EVT), Some(ev)) => format!("evt {ev:#04x}"),
                    (Some(t), _) => format!("h4 {t:#04x} len {}", p.len()),
                    (None, _) => "empty".to_string(),
                };
                let n = kinds.entry(key).or_insert(0);
                *n = n.saturating_add(1);
            }
        }
        log(&format!("before HCI_Reset: {pending} frames in 200 ms ({pending_le} LE Meta) {kinds:?}"));
        if let Some(ev) = bad {
            // The stream is out of frame (we started reading mid-event); a Command Complete would
            // be swallowed. Only reopening the channel resynchronises it.
            log(&format!("stream out of frame (impossible event code {ev:#04x}); rebinding without HCI_Reset (round {round})"));
            let Hci { fd, pcap: p, .. } = hci;
            pcap = p;
            if usb_reset {
                index = usb_reset_controller(mgmt, index, fd)?;
            }
            continue;
        }

        // One HCI_Reset per bind. A controller that does not answer stays silent on this
        // socket (S01 run: retries never helped), so the fallback is closing and rebinding.
        // Normal reply on the USB-BT500: median 11.6 ms, max 22.1 ms in 130 resets (S01 run 4);
        // an unanswered reset never arrived late.
        match hci.cmd_t("HCI_Reset", OP_RESET, &[], RESET_TIMEOUT) {
            Ok(_) => {
                if round > 1 {
                    log(&format!("HCI_Reset answered (round {round})"));
                }
                return Ok((hci, index));
            }
            Err(e) => log(&format!("controller unresponsive: {e} (round {round})")),
        }
        if round < 5 {
            log(&format!("rebinding (round {round})"));
        }
        let Hci { fd, pcap: p, .. } = hci;
        pcap = p;
        if usb_reset {
            index = usb_reset_controller(mgmt, index, fd)?;
        }
    }
    Err(format!("hci{index}: no working takeover in 5 rounds"))
}

/// Finds the hciN of a USB dongle by `VID:PID[:SERIAL]` (hex IDs as in sysfs), waiting up to
/// 15 s for it to appear. Selecting by USB identity instead of index keeps the helper on the
/// right dongle when indexes move (USB reset, replug, a second adapter).
fn wait_usb_hci(sel: &str) -> Res<u16> {
    let mut parts = sel.split(':');
    let (Some(vid), Some(pid)) = (parts.next(), parts.next()) else {
        return Err(format!("bad USB selector {sel:?}, want VID:PID[:SERIAL]"));
    };
    let serial = parts.next();
    let attr = |d: &std::path::Path, f: &str| std::fs::read_to_string(d.join(f)).ok().map(|v| v.trim().to_owned());
    let t0 = Instant::now();
    loop {
        if let Ok(dir) = std::fs::read_dir("/sys/class/bluetooth") {
            for e in dir.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let Some(n) = name.strip_prefix("hci").and_then(|n| n.parse::<u16>().ok()) else { continue };
                let Ok(iface) = std::fs::canonicalize(e.path().join("device")) else { continue };
                let Some(usb) = iface.parent() else { continue };
                if attr(usb, "idVendor").as_deref() == Some(vid)
                    && attr(usb, "idProduct").as_deref() == Some(pid)
                    && serial.is_none_or(|s| attr(usb, "serial").as_deref() == Some(s))
                {
                    log(&format!("USB {sel} is hci{n} ({}, waited {:?})", usb.display(), t0.elapsed()));
                    return Ok(n);
                }
            }
        }
        if t0.elapsed() > Duration::from_secs(15) {
            return Err(format!("no Bluetooth controller for USB {sel} after 15 s"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn run() -> Res<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--list") {
        // Prints the mgmt index list, one index per line (used by takeover.sh).
        for i in Mgmt::open()?.index_list()? {
            println!("{i}");
        }
        return Ok(());
    }
    let usage = "usage: s01-hci-userchannel <hci-index | usb:VID:PID[:SERIAL]> <out.pcapng> [seconds] [--legacy] [--coded] [--stats=SECS] [--usb-reset]";
    let target = args.get(1).ok_or(usage)?;
    let out = args.get(2).ok_or(usage)?;
    let seconds: Option<u64> = args.get(3).and_then(|s| s.parse().ok());
    let force_legacy = args.iter().any(|a| a == "--legacy");
    let want_coded = args.iter().any(|a| a == "--coded");
    let stats_every = Duration::from_secs(
        args.iter().find_map(|a| a.strip_prefix("--stats=")?.parse().ok()).unwrap_or(10).max(1),
    );

    // SAFETY: installing a handler that only stores to an atomic is async-signal-safe.
    unsafe {
        libc::signal(libc::SIGINT, on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t);
    }

    let mgmt = Mgmt::open()?;
    let index = match target.strip_prefix("usb:") {
        Some(sel) => wait_usb_hci(sel)?,
        None => target.trim_start_matches("hci").parse().map_err(|_| usage)?,
    };
    let usb_reset = args.iter().any(|a| a == "--usb-reset");
    let (mut hci, index) = take_and_reset(&mgmt, index, out, usb_reset)?;
    log(&format!("controller ready as hci{index}"));
    let v = hci.cmd("Read_Local_Version", OP_READ_LOCAL_VERSION, &[])?;
    let hci_ver = v.get(1).copied().unwrap_or(0);
    log(&format!("HCI version {hci_ver:#04x}, manufacturer {:#06x}", le16(&v, 5).unwrap_or(0)));

    let cmds = hci.cmd("Read_Local_Supported_Commands", OP_READ_LOCAL_COMMANDS, &[])?;
    // Supported Commands octet 37 bits 5/6: LE Set Extended Scan Parameters / Enable.
    // Return params start with status, so octet N is at index N + 1.
    let ext_ok = cmds.get(38).is_some_and(|o| o & 0x60 == 0x60);
    let feats = hci.cmd("LE_Read_Local_Supported_Features", OP_LE_READ_FEATURES, &[])?;
    // LE feature bit 11: LE Coded PHY.
    let coded_ok = feats.get(2).is_some_and(|o| o & 0x08 != 0);
    log(&format!("extended scan supported: {ext_ok}, LE Coded PHY supported: {coded_ok}"));

    // Default event mask plus LE Meta (bit 61).
    hci.cmd("Set_Event_Mask", OP_SET_EVENT_MASK, &0x2000_1FFF_FFFF_FFFFu64.to_le_bytes())?;
    // LE default events plus Advertising Report (bit 1) and Extended Advertising Report (bit 12).
    hci.cmd("LE_Set_Event_Mask", OP_LE_SET_EVENT_MASK, &0x0000_0000_0000_101Fu64.to_le_bytes())?;

    let se = hci.read_scan_enable()?;
    log(&format!("Read_Scan_Enable = {se:#04x}"));
    if se != 0 {
        return Err(format!("Read_Scan_Enable {se:#04x} != 0x00 at start: SUSPENDED"));
    }

    let extended = ext_ok && !force_legacy;
    let [il, ih] = SCAN_INTERVAL.to_le_bytes();
    let [wl, wh] = SCAN_WINDOW.to_le_bytes();
    if extended {
        let coded = want_coded && coded_ok;
        let phys: u8 = if coded { 0x05 } else { 0x01 };
        let mut p = vec![0x00, 0x00, phys];
        for _ in 0..phys.count_ones() {
            // scan type 0x00 = passive
            p.extend_from_slice(&[0x00, il, ih, wl, wh]);
        }
        hci.cmd("LE_Set_Extended_Scan_Parameters", OP_LE_SET_EXT_SCAN_PARAMS, &p)?;
        hci.cmd("LE_Set_Extended_Scan_Enable", OP_LE_SET_EXT_SCAN_ENABLE, &[0x01, 0x00, 0, 0, 0, 0])?;
        log(&format!("passive EXTENDED scan on (1M{}), duplicates not filtered", if coded { " + Coded" } else { "" }));
    } else {
        // scan type 0x00 = passive, own address public, accept all.
        hci.cmd("LE_Set_Scan_Parameters", OP_LE_SET_SCAN_PARAMS, &[0x00, il, ih, wl, wh, 0x00, 0x00])?;
        hci.cmd("LE_Set_Scan_Enable", OP_LE_SET_SCAN_ENABLE, &[0x01, 0x00])?;
        log("passive LEGACY scan on, duplicates not filtered");
    }

    let start = Instant::now();
    let mut next_check = start + SCAN_ENABLE_CHECK;
    let mut next_stats = start + stats_every;
    let mut result = Ok(());
    while !STOP.load(Ordering::SeqCst) && seconds.is_none_or(|s| start.elapsed() < Duration::from_secs(s)) {
        if let Some(p) = read_packet(&hci.fd, Duration::from_millis(500))? {
            hci.pcap.frame(true, &p)?;
            hci.on_packet(&p);
        }
        let now = Instant::now();
        if now >= next_check {
            next_check = now + SCAN_ENABLE_CHECK;
            let se = hci.read_scan_enable()?;
            log(&format!("Read_Scan_Enable = {se:#04x}"));
            if se != 0 {
                result = Err(format!("Read_Scan_Enable {se:#04x} != 0x00: SUSPENDED"));
                break;
            }
        }
        if now >= next_stats {
            next_stats = now + stats_every;
            let s = &hci.stats;
            log(&format!(
                "events {} adv {} ext_adv {} scan_rsp {}",
                s.events, s.adv_reports, s.ext_adv_reports, s.scan_responses
            ));
            hci.pcap.flush()?;
        }
    }

    log("stopping scan");
    if extended {
        hci.cmd("LE_Set_Extended_Scan_Enable", OP_LE_SET_EXT_SCAN_ENABLE, &[0x00, 0x00, 0, 0, 0, 0])?;
    } else {
        hci.cmd("LE_Set_Scan_Enable", OP_LE_SET_SCAN_ENABLE, &[0x00, 0x00])?;
    }
    let se = hci.read_scan_enable()?;
    log(&format!("Read_Scan_Enable at end = {se:#04x}"));
    hci.pcap.flush()?;
    let s = &hci.stats;
    log(&format!(
        "done after {:?}: events {} adv {} ext_adv {} scan_rsp {} -> {out}",
        start.elapsed(),
        s.events,
        s.adv_reports,
        s.ext_adv_reports,
        s.scan_responses
    ));
    result
}

fn main() {
    if let Err(e) = run() {
        log(&format!("error: {e}"));
        std::process::exit(1);
    }
}
