//! P0 spike S12 (`docs/p0/s12.md`): a key in a kernel keyring must survive a `kill -9` and
//! systemd restart of the daemon, and be gone after a reboot and after `lock`.
//!
//! Usage: `s12-keyring daemon|read|lock|probe <persistent|user>`
//! - `persistent`: the per-user persistent keyring (`keyctl_get_persistent`), as S12 prescribes.
//! - `user`: the per-user keyring (`KEY_SPEC_USER_KEYRING`), the fallback when the kernel has no
//!   `CONFIG_PERSISTENT_KEYRINGS`.
//!
//! The key is 32 random bytes of type `user`, description `bluewatch:s12`, with possessor-only
//! permissions. Only a short FNV fingerprint of it is ever printed.

use std::ffi::CString;
use std::time::Duration;

const KEYCTL_GET_KEYRING_ID: libc::c_long = 0;
const KEYCTL_REVOKE: libc::c_long = 3;
const KEYCTL_SETPERM: libc::c_long = 5;
const KEYCTL_SEARCH: libc::c_long = 10;
const KEYCTL_READ: libc::c_long = 11;
const KEYCTL_GET_PERSISTENT: libc::c_long = 22;
const KEY_SPEC_SESSION_KEYRING: libc::c_long = -3;
const KEY_SPEC_USER_KEYRING: libc::c_long = -4;
/// Possessor: view, read, write, search, link, setattr. Nobody else: nothing.
const KEY_POS_ALL: libc::c_long = 0x3f00_0000;
const DESC: &str = "bluewatch:s12";

type Res<T> = Result<T, String>;

fn errno(what: &str) -> String {
    format!("{what}: {}", std::io::Error::last_os_error())
}

fn log(msg: &str) {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    println!("[{t:.3}] pid {} {msg}", std::process::id());
}

fn keyctl(op: libc::c_long, a: libc::c_long, b: libc::c_long, c: libc::c_long, d: libc::c_long) -> libc::c_long {
    // SAFETY: keyctl takes integer or pointer arguments; every pointer passed by callers points
    // to live memory of the stated length.
    unsafe { libc::syscall(libc::SYS_keyctl, op, a, b, c, d) }
}

/// The keyring to use, linked into this process's session keyring so the process possesses it.
fn keyring(kind: &str) -> Res<libc::c_long> {
    let id = match kind {
        // uid -1: our own; linked into the session keyring (possession).
        "persistent" => keyctl(KEYCTL_GET_PERSISTENT, -1, KEY_SPEC_SESSION_KEYRING, 0, 0),
        "user" => keyctl(KEYCTL_GET_KEYRING_ID, KEY_SPEC_USER_KEYRING, 1, 0, 0),
        _ => return Err(format!("unknown keyring {kind:?}")),
    };
    if id < 0 { Err(errno(&format!("{kind} keyring"))) } else { Ok(id) }
}

fn find(ring: libc::c_long) -> Res<Option<libc::c_long>> {
    let ty = CString::new("user").map_err(|e| e.to_string())?;
    let desc = CString::new(DESC).map_err(|e| e.to_string())?;
    let id = keyctl(KEYCTL_SEARCH, ring, ty.as_ptr() as libc::c_long, desc.as_ptr() as libc::c_long, 0);
    if id >= 0 {
        return Ok(Some(id));
    }
    match std::io::Error::last_os_error().raw_os_error() {
        Some(libc::ENOKEY) => Ok(None),
        _ => Err(errno("search")),
    }
}

fn read(key: libc::c_long) -> Res<Vec<u8>> {
    let mut buf = vec![0_u8; 64];
    let n = keyctl(KEYCTL_READ, key, buf.as_mut_ptr() as libc::c_long, buf.len() as libc::c_long, 0);
    if n < 0 {
        return Err(errno("read"));
    }
    buf.truncate(n as usize);
    Ok(buf)
}

fn fingerprint(b: &[u8]) -> String {
    let h = b.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &x| (h ^ u64::from(x)).wrapping_mul(0x100_0000_01b3));
    format!("{:08x}", h >> 32)
}

fn create(ring: libc::c_long) -> Res<libc::c_long> {
    let mut data = [0_u8; 32];
    // SAFETY: data is 32 writable bytes.
    let got = unsafe { libc::getrandom(data.as_mut_ptr().cast(), data.len(), 0) };
    if got != 32 {
        return Err(errno("getrandom"));
    }
    let ty = CString::new("user").map_err(|e| e.to_string())?;
    let desc = CString::new(DESC).map_err(|e| e.to_string())?;
    // SAFETY: valid C strings and a 32-byte buffer.
    let key = unsafe {
        libc::syscall(libc::SYS_add_key, ty.as_ptr(), desc.as_ptr(), data.as_ptr(), data.len(), ring)
    };
    data.fill(0);
    if key < 0 {
        return Err(errno("add_key"));
    }
    if keyctl(KEYCTL_SETPERM, key, KEY_POS_ALL, 0, 0) < 0 {
        return Err(errno("setperm"));
    }
    Ok(key)
}

fn run() -> Res<()> {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("");
    let kind = args.get(2).map(String::as_str).unwrap_or("user");
    match mode {
        "probe" => {
            for k in ["persistent", "user"] {
                match keyring(k) {
                    Ok(id) => log(&format!("{k} keyring: id {id}")),
                    Err(e) => log(&format!("{k} keyring: {e}")),
                }
            }
            Ok(())
        }
        "read" => {
            let ring = keyring(kind)?;
            match find(ring)? {
                None => log(&format!("{kind}: no key {DESC}")),
                Some(k) => match read(k) {
                    Ok(b) => log(&format!("{kind}: key {k} readable, {} bytes, fp {}", b.len(), fingerprint(&b))),
                    Err(e) => log(&format!("{kind}: key {k} not readable: {e}")),
                },
            }
            Ok(())
        }
        "lock" => {
            let ring = keyring(kind)?;
            let k = find(ring)?.ok_or("no key to lock")?;
            if keyctl(KEYCTL_REVOKE, k, 0, 0, 0) < 0 {
                return Err(errno("revoke"));
            }
            log(&format!("{kind}: key {k} revoked"));
            Ok(())
        }
        "daemon" => {
            let ring = keyring(kind)?;
            log(&format!("daemon start, {kind} keyring {ring}"));
            match find(ring)? {
                Some(k) => match read(k) {
                    Ok(b) => log(&format!("key {k} found after restart, fp {}", fingerprint(&b))),
                    Err(e) => log(&format!("key {k} found but not readable: {e}")),
                },
                None => {
                    let k = create(ring)?;
                    log(&format!("no key; created key {k}, fp {}", fingerprint(&read(k)?)));
                }
            }
            loop {
                std::thread::sleep(Duration::from_secs(5));
                match find(ring)?.map(read) {
                    Some(Ok(b)) => log(&format!("key readable, fp {}", fingerprint(&b))),
                    Some(Err(e)) => log(&format!("key not readable: {e}")),
                    None => log("key gone"),
                }
            }
        }
        _ => Err("usage: s12-keyring daemon|read|lock|probe <persistent|user>".into()),
    }
}

fn main() {
    if let Err(e) = run() {
        log(&format!("error: {e}"));
        std::process::exit(1);
    }
}
