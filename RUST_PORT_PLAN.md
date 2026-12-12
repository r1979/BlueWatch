# BlueWatch → Rust: port plan

Status: proposal, revision 10.1 (**final paper revision**). Nine independent reviews are folded in (Appendix A). Maintainer decisions D1–D3 and D5–D10 are taken; D4 is open (§0.2). **Paper review is closed; open questions are P0 spikes (§14, §16).**
Baseline: BlueWatch 2.1.0 (`dfb225d`), Python.

---

## 0. Summary

- Port the whole product to Rust: daemon, radios, storage, API, ear agent.
- One UI codebase, **Leptos (wasm)**. The Rust server serves it as the web app, and **Tauri v2** wraps it for desktop (v3.0) and mobile (v3.1).
- **Evidence mode** supports ISO/IEC 27037 procedures. It ships in v3.2 and covers:
  - a master switch with two-person control
  - cases
  - passive raw capture across the whole instance
  - integrity chains anchored by an RFC 3161 TSA and the Sigstore Rekor public log
  - chain of custody signed with smartcards
  - Annex B export

  Every hook it needs is built into v3.0.
- **Zero tech debt by construction:** one way to do each thing, decisions in ADRs, no legacy paths, lean blocking gates.
- **Misuse resistance and operator safety** are designed in (§10), with the remaining risk stated honestly.
- Python 2.1 is **not patched**. Its known issues are listed (§11) and must not be reproduced.

### 0.1 Releases and estimate
| Release | Content | Estimate (1 dev, 30 % contingency) |
|---|---|---|
| **v3.0** | Rust backend, `/api/v1` + SSE, Leptos web UI, Tauri desktop, auth (roles, TOTP, WebAuthn where possible), misuse controls, import from 2.1 | ~18 months |
| **v3.1** | Tauri mobile (remote mode) | ~1.5 months |
| **v3.2** | Evidence mode (TPM 2.0 hardware), anchoring, validation dossier | ~11.5 months |
| **Total** | | **~31 months** (~38 months at 60 % contingency; with bus factor 1, 30 % is the optimistic case) |

### 0.2 Maintainer decisions (each recorded as an ADR)
| # | Decision | ADR |
|---|---|---|
| D1 | **Mobile (v3.1) is kept** | 013 |
| D2 | **Anchoring = RFC 3161 TSA + Sigstore Rekor public log**, no self-hosted witness (§8.7) | 014 |
| D3 | **Evidence mode is built unconditionally**; the project has the mandate | 015 |
| D4 | Nightly tooling depth (loom, mutation testing, iai, ZAP): **open**, kept until decided | — |
| D5 | **No fork-detection claim.** Rekor stays as a public, independent existence anchor; entries remain unlinkable | 018 |
| D6 | **Evidence mode requires a TPM 2.0** (Pi + SPI TPM module, or x86 with TPM 2.0), used for the keystore key, device binding and build attestation | 019 |
| D7 | **Case-key escrow: 2-of-n** Shamir shares on DEFR/DES cards, **n ≥ 3 enforced** | 020 |
| D8 | **No automatic resume after a host reboot**, on any hardware. A reboot always needs two card holders, and the at-rest key is unlocked with the TPM **plus** a card | 021 |
| D9 | **Only attestable cards:** OpenPGP cards with on-card key generation and attestation (YubiKey class) | 022 |
| D10 | **Wired or cellular uplink** for evidence hosts; Wi-Fi uplink not allowed while ON | 023 |

---

## 1. Current system (2.1.0)

Sizes are approximate (`wc -l`, `grep`).

| Area | Files | Notes |
|---|---|---|
| Daemon | `daemon.py`, `config.py` | asyncio tasks per radio, retention, export |
| Storage | `db.py` (~5.5k), `archive.py` | aiosqlite, WAL, 26 tables, ad-hoc migrations |
| Decoding | `classifier.py`, `advdecode.py`, `sensordecode.py`, `fastpair*.py`, `sigtypes.py`, `patterns.py`, `rpa.py`, `company_identifiers.py`, `gattnames.py` + 4 CSV tables | pure logic |
| BLE | `scanner.py` (bleak, active discovery, `hciconfig`/`hcitool`/`bluetoothctl` recovery), `active_scan.py` (GATT), `livesignal.py` | no passive scanning today |
| Other radios | `wifi.py`, `wifi_sniffer.py`, `sdr.py`, `rtl433.py`, `rfband.py`, `rfactivity.py`, `rfstations.py`, `ears.py`, `perimeter.py` | subprocess wrappers |
| ESP32 | `esp32_scanner.py` | third-party firmware (blesploit, MIT), WebSocket |
| Mesh / LoRa | `meshlog.py`, `meshpackets.py`, `meshnodes.py`, `meshmap.py`, `meshradar.py`, `meshtx.py`, `meshactivity.py`, `lorasniff.py`, `lorawan.py` | meshtastic (GPL-3, optional), meshcore |
| Network / misc | `mdns.py`, `notifications.py` (ntfy), `wigle.py`, `tls.py`, `prometheus.py`, `sites.py`, `crowd.py`, `watchnames.py`, `timefmt.py` | |
| Web | `webapp/server.py` (aiohttp, ~145 routes), `templates.py` (630 KB inline HTML/CSS/JS) + 6 page templates | server-rendered strings, JS polling |
| Ear agent | `ear_agent.py` | remote Linux BLE listener (active discovery) |
| Tests | `tests/` (43 files) | pytest, mostly logic |

---

## 2. Principles (binding)

1. **One way to do each thing.** No compat aliases, no legacy UI, no polling next to SSE, no "X or Y" in code.
2. **Every architectural choice is an ADR** in `docs/adr/`. Changing a choice means writing a new ADR.
3. **Dependency direction is enforced in CI:** `model ← decode ← {store, radio-*} ← core ← server`. The UI depends only on `model`, `client` and `ui-core`. Only `bluewatch-hci` links `bw-hci`; the daemon and the ear reach it through IPC types in `bw-model` (ADR-026).
4. **Errors:** `thiserror` per library crate, `anyhow` only in binaries. No `unwrap`/`expect`/`panic` outside tests. Nothing is swallowed silently.
5. **Time:** newtype `UtcMs` everywhere. Local time exists only in the UI.
6. **Schema:** clean v1 + forward-only numbered migrations, each tested from empty and from the previous release.
7. **Config:** one typed struct, validated once, with a digest.
8. **Feature flags:** at most two, `meshtastic` (GPL-3) and `forensic`, with all combinations tested. Fakes instead of flags.
9. **Unsafe and privilege:** `forbid` except in `bw-hci` (audited, `// SAFETY:` on every block). `bw-hci` runs only inside the separate `bluewatch-hci` helper process, the only process with `CAP_NET_ADMIN` (§4).
10. **No orphan TODOs:** every `TODO`/`FIXME` carries an issue number. No `#[allow]` without a reason.
11. **Expiry for temporary code:** `bluewatch-import` ships through v3.2 and is removed in v3.3, aligned with Python 2.1 availability (§13).
12. **Budgets** can only be loosened by an ADR.
13. **Owners by role, not by name:**
    - The **maintainer** owns code, docs and budgets, with a review at every release.
    - An **external legal reviewer** signs off the legal templates before v3.2.

---

## 3. Architecture

```
crates/
  bw-model      DTOs + domain types (serde, no I/O)
  bw-decode     classifier, AD/sensor/fastpair/LoRaWAN/mesh decoders, RPA/IRK; data tables embedded + versioned
  bw-store      SQLite (SQLCipher build) via rusqlite + refinery; one writer thread + read pool
  bw-hci        HCI user channel: passive LE scan (legacy + extended) + H4 capture (only crate with `unsafe`)
  bw-radio-ble  BlueZ via bluer (D-Bus): monitor-mode discovery, GATT probe, adapter power
  bw-radio-wifi nl80211 via neli; RX-only monitor capture
  bw-radio-sdr  rtl_433 / rtl_power / hackrf supervisors
  bw-mesh       Meshtastic protobuf (feature `meshtastic`, GPL-3) + MeshCore codec; node role control
  bw-net        mDNS, WiGLE, ntfy, site federation, ear protocol
  bw-core       supervisor, event bus, alerts, crowd, perimeter, rollups, misuse limits, outbound policy
  bw-auth       users, roles, argon2id, TOTP, WebAuthn (conditional), sessions, tokens
  bw-card       OpenPGP smartcard: custody signatures, key unwrap (v3.2)
  bw-anchor     RFC 3161 client + verifier, Rekor client + proofs, drand beacon, Sigstore TUF (v3.2)
  bw-evidence   (feature `forensic`) cases, raw log, sealing, custody, audit, bundles
  bw-server     axum: /api/v1 + SSE, static UI, TLS, metrics
  bw-client     typed API client (reqwest native / fetch wasm)
  bw-ui-core    view-models
  bw-ui         Leptos CSR app
  bw-app        Tauri v2 shell
bins/
  bluewatch          daemon + server
  bluewatch-ear      remote ear agent (passive capture through its own bluewatch-hci helper when it has a dongle)
  bluewatch-hci      privileged helper: owns the evidence dongle (CAP_NET_ADMIN only, no root), streams H4 frames over a Unix socket
  bluewatch-import   2.1 → v1 importer (removed in v3.3)
```

### Crate decisions (each has an ADR)
| Need | Choice | ADR |
|---|---|---|
| BLE | §4: bluer for monitor, bw-hci for evidence, dedicated dongle | 001 |
| Async runtime | tokio | 002 |
| HTTP | axum + tower-http / reqwest (rustls) | 003 |
| SQLite | rusqlite `bundled-sqlcipher` for every DB (monitor DB keyed by the at-rest key provider, ADR-024) + refinery; one writer thread; r2d2 read pool; WAL; `temp_store=MEMORY` | 004 |
| Wi-Fi | neli + pcap-file | 005 |
| Crypto primitives | RustCrypto: sha2, hkdf, ed25519-dalek, p256, aes/ctr, chacha20poly1305; age (bundles) | 006 |
| Time | jiff | 007 |
| OpenAPI | utoipa | 008 |
| UI | Leptos CSR; MapLibre + uPlot loaded per route | 009 |
| App shell | Tauri v2 + keyring + updater | 010 |
| Encryption at rest | §8.9 | 011 |
| Update security | TUF (`tough`), §13 | 012 |
| **At-rest key provider** | trait with two providers. **Keyfile** (default, monitor mode, v3.0): random key in a `0600` file owned by `bluewatch`, optionally TPM-sealed without PCRs; stated protection: none against someone holding the SD card unless TPM-sealed, and unattended restart works. **TPM + card** (evidence hosts, §8.8): enrolment runs `PRAGMA rekey` on the monitor DB and re-wraps secrets; from then on monitor mode on that host also stays locked after a reboot (D8) | 024 |
| **DEFR signing and key wrapping** | **OpenPGP card with on-card key attestation** (D9; YubiKey 5 is the only family confirmed so far, P0 spike) via PC/SC (`openpgp-card`): real signatures (Ed25519 or P-256) + ECDH decryption for unwrapping | 016 |
| **Anchoring** | `bw-anchor`: RFC 3161 (CMS/ASN.1 via `cms`/`x509-cert`), Rekor v2 client, drand client, Sigstore TUF trust root | 017 |
| mDNS / TLS / metrics / logs / CLI | mdns-sd / rustls + rcgen / metrics / tracing / clap | — |

### Runtime design
- **Sensor trait:** every radio yields `RawFrame { sensor_id, ts_utc: UtcMs, ts_mono, boot_id, bytes, meta }`. Fakes implement the trait.
- **Event bus:** RawFrame → decode → `Event` → bounded `broadcast` → writer, alerts, SSE. Drops are counted, never silent.
- **Supervisor:** a task tree with restart backoff, health per sensor, and `sd_notify` watchdog.
- **Outbound policy:** one allowlisted module through which every outbound connection goes (§10.3).
- **Data tiers:** raw → minute → hour rollups (§9). Daily CSV export kept.

---

## 4. BLE architecture (ADR-001)

Facts:
- BlueZ D-Bus discovery always scans **actively**. The 2.1 scanner and ear agent rely on it.
- A host adapter sees only **HCI LE Advertising Reports**, filtered by the controller.
- Passive scanning needs the **HCI user channel**: the adapter must be **down**, and binding gives one process exclusive use. While it is bound, mgmt (and bluetoothd) lose the controller; after it closes, the kernel re-registers it.
- **bluetoothd has no per-adapter ignore setting.** On hot-plug, mgmt/bluetoothd may power the adapter before the user-channel bind, which is a race.

**Decision: evidence capture uses a dedicated USB dongle only.**

| Role | Adapter | Stack |
|---|---|---|
| Monitor | built-in or any | bluetoothd + `bw-radio-ble` |
| Evidence | dedicated dongle from the supported list | `bw-hci`, user channel held for the whole time ON |

**Taking the dongle away from bluetoothd:**
- **Kernel facts:** when a controller registers (boot, hot-plug or rebind), the kernel itself powers it for setup (`HCI_SETUP`, then `HCI_AUTO_OFF`) before any userspace runs, and mgmt announces the index to bluetoothd in the same window. A user-channel bind returns `EBUSY` during INIT/SETUP/CONFIG and while the adapter is up.
- **Mechanism:**
  1. BlueZ `main.conf` with **`AutoEnable=false`** on evidence hosts. Bluetoothd's effective configuration can't be read, so the preflight checks the file **and** that bluetoothd started after the file's last change.
  2. The helper waits for the dongle (by USB vendor/product/serial) to leave setup, then **binds the user channel**. In the `HCI_AUTO_OFF` window the bind succeeds even though the adapter is formally up (the kernel allows a user-channel bind while `HCI_AUTO_OFF` is set).
  3. On `EBUSY` (someone powered it on), it sends mgmt power-off and binds again, with a bounded retry.
  4. It **verifies through mgmt** that the index has been removed and that bluetoothd lists no such adapter.

  On hot-plug while ON, the same sequence runs. Until it succeeds, the dongle is "not owned" and capture is suspended for that sensor.
- **`AutoEnable` is global:** with `AutoEnable=false`, the monitor adapter and ear adapters also stay off after boot, hot-plug or a bluetoothd restart. `bw-radio-ble` therefore **powers its own adapter by address** through D-Bus (`Adapter1.Powered`), allowed for the `bluewatch` user by a BlueZ D-Bus policy file shipped by the installer. It never touches adapters it doesn't own. Ears do the same.
- **No driver unbind/rebind:** the `btusb` bind/unbind files are root-only driver attributes and add nothing over binding in the auto-off window.
- **Privilege model:** `bluewatch-hci` is a small process (systemd unit, `AmbientCapabilities=CAP_NET_ADMIN`, `NoNewPrivileges`, its own user, **no root and no sysfs writes**). It owns only the user-channel socket and mgmt commands. It streams H4 frames plus timestamps to the daemon over a Unix socket, and accepts only scan-start and scan-stop. The daemon holds no capabilities.

**Scan configuration:**
- passive
- **duplicate filtering off**
- **LE Extended scan commands** on BT 5 controllers (legacy commands on older ones; never mixed)
- PHYs 1M + Coded where supported

**Capture:** pcapng `LINKTYPE_BLUETOOTH_HCI_H4_WITH_PHDR` (201), with a 4-byte direction header in network byte order (0 = sent, 1 = received).

**Documented limits:** no SCAN_RSP data; "raw" means HCI events after controller filtering; an optional link-layer sniffer may be added later as a separate sensor.

**P0 spike exit criteria** (Pi 3 + Pi 4, ≥ 2 dongle models, ≥ 1 BT 5):
- passive capture with duplicate filtering off, legacy and extended
- **zero scan requests** from the dongle, verified by a reference sniffer; **no BR/EDR page or inquiry responses** from any adapter on the host or ears (BR/EDR-capable sniffer or a second host paging the address)
- **N/N successful takeovers** (N = 100) after kill -9 of the helper, USB hot-plug and bluetoothd restart, with `AutoEnable=false`. Also measured with `AutoEnable=true`, to document why it is refused
- the monitor adapter (and ear adapters) power on by address in all those cases, without touching the evidence dongle
- capture loss measured against the reference sniffer (the method in §8.12)

---

## 5. Storage and migration

- **Clean v1 schema:** UTC ms, foreign keys, indexes designed from the queries.
- **Databases (SQLCipher builds):** monitor DB `bluewatch.db` (at-rest key provider, ADR-024), per-case stores (case key, v3.2).
- **`bluewatch-import`:** streaming, resumable, progress shown, can run on another machine. Converts local times to UTC. Never writes to the source. Tested on real DBs ≥ 10 GB.
- **Passwords are not imported.** The first login uses a one-time code printed by the importer.
- **Importer status (P2):** tables, settings (credentials as secrets; settings no v1 setting covers yet kept verbatim under `legacy_v21` for the phases that own them) and hourly presence are imported and resume after a stop. The one-time login code arrives with `bw-auth`.
- **Parity:** semantically equal, normalised results (UTC, v1 shapes, §11 exclusions).
- **Fixture exporter:** Python 2.1 with `pip --require-hashes` in a network-less container. Outputs committed once and reviewed. Never part of the build.

---

## 6. Server, API, security

- **API:** only `/api/v1/*` + `/api/v1/stream` (SSE). OpenAPI generated from code. Breaking changes → `/api/v2`.
- **Static UI:** embedded assets, strict CSP, WCAG 2.2 AA.
- **Auth (`bw-auth`):**
  - Passwords: argon2id.
  - Login rate limiting per IP and account.
  - Sessions in the DB, rotated, purged; "log out everywhere".
  - **TOTP** for every role, with **last-used-step replay protection**.
  - **WebAuthn** as an extra login factor where the server has a real hostname and a trusted certificate.
  - Roles: `admin`, `operator`, `viewer`; v3.2 adds `defr`, `des`, `assessor`.
- **DEFR actions (v3.2):** arming, disarming, epochs, custody signatures and key enrolment need an **OpenPGP card** (ADR-016).
  - Records are signed by the card itself. FIDO2 is login-only, because it can't sign arbitrary records or wrap keys.
  - **Signing surfaces:** the desktop app (PC/SC) and the CLI on the Pi itself or any Linux host (`pcscd`). **Mobile does not sign** (no PC/SC on Tauri mobile; NFC OpenPGP is not planned). The web UI only shows these actions.
  - **Countersigning** happens on any signing surface. A pending action waits up to 15 min for the countersignature, then lapses.
- **Clients:**
  - Web: `SameSite=Strict; HttpOnly; Secure` cookies.
  - Apps and API: scoped, revocable bearer tokens.
- **TLS and pinning:**
  - HTTPS by default (rcgen self-signed, or ACME/own certificate).
  - Apps call the API **only through the native `bw-client`**. SSE is bridged to the UI through a Tauri **channel**.
  - The certificate is pinned on first use. If the fingerprint changes, the app **blocks hard** and shows the old and new fingerprints; re-pinning needs an admin login on the server plus confirmation in the app.
  - The server can announce a planned certificate rotation (the next fingerprint, signed with the current key), so the app re-pins without a block.
- **`/metrics`:** 127.0.0.1 by default, with a token.
- **Secrets at rest:** wrapped by the at-rest key from the key provider (ADR-024; §8.8 on evidence hosts). Never returned by the API.
- **Ear protocol:**
  - TLS with a pinned server certificate.
  - Ed25519 ear key, enrolled with a one-time code and fingerprint confirmation, revocable.
  - Frames are signed, with seq + nonce.
  - Ears report their clock (§8.6) and scan mode.
- **ESP32 (third-party firmware):** monitor-only, excluded from evidence mode.

---

## 7. UI: Leptos everywhere, Tauri for apps

| | Web | Desktop (v3.0) | Mobile (v3.1) |
|---|---|---|---|
| Shell | browser | Tauri v2 | Tauri v2 |
| UI code | `bw-ui` | same build | same build |
| API + SSE | browser fetch / EventSource | native `bw-client` + Tauri channel | native `bw-client` + Tauri channel |
| Mode | — | remote, or local sensor (daemon as sidecar on loopback) | remote only, no sidecar configuration |
| Native | — | tray, notifications, file save, deep links, signed updates, **OpenPGP card (PC/SC)** | notifications |

- **Pages:** Dashboard, Device Details, Radar, Drone warning, RF, Mesh, Crowd, Ears, Settings. Evidence pages come in v3.2; card actions are desktop only.
- **Shared screen logic:** in `bw-ui-core`, unit-tested.
- **Budgets:** measured in P0 per route and enforced in CI. Starting target ≤ 500 KB brotli wasm for the initial route; JS libraries budgeted separately and loaded per route; an ADR if a target can't be met. Dashboard interactive in ≤ 3 s at a 4× CPU throttle.
- **Accessibility:** WCAG 2.2 AA, axe in E2E. **i18n:** Fluent, English first.
- **Cutover:** Python stays the product until parity. No legacy UI in Rust.

---

## 8. Evidence mode — ISO/IEC 27037 support (v3.2)

Sources: ISO/IEC 27037:2012 (cl. 5–7, Annex B), `biblio/ISO27037_DigitalEvidenceforDEFR.pdf`, Luthfi et al., JOIV 10(4) 2026. Tool validation follows ISO/IEC 27041; replay and analysis follow 27042.

### 8.1 Scope, claims, threat model
- 27037 guides **people and procedures**. BlueWatch publishes a **support matrix** (§8.11) and never claims to be "compliant".
- BlueWatch is a **live acquisition tool for wireless sources** (cl. 7.2).
- **What anchors prove, and what they don't:**
  - Anchors prove that the chain **existed in its anchored form by time T**, and that it was not changed afterwards.
  - They **do not prove the capture is genuine.** Root on the device holds the unwrapped signing keys in memory, so it can fabricate plausible records in real time, or keep two chains and anchor both.
  - The defences are procedural (device custody, the two-person rule, sealing the device) and detective:
    - **Tamper window:** data not yet anchored can be altered for up to 5 min (the TSA cadence).
    - **No fork detection (D5):** a root attacker can keep two chains and anchor both. Rekor entries are deliberately unlinkable, so nothing public connects them. BlueWatch makes **no claim** that such a fork would be detected.
    - **Reboots** are a substitution risk, so a reboot always needs two card holders to resume (D8, §8.2). The running build is reported through a **TPM quote** (§8.2). Its strength is stated per host: **firmware-rooted** on x86 with measured boot checked, **kernel-reported** on Pi (no measured boot: a replaced kernel could fake the IMA log), **self-reported** for ears (no TPM). Reports and Annex B carry the label.

    The tamper window and the absence of fork detection are stated in every report and in Annex B.
- **Time:** device timestamps are **claims**. Each record gets a **time interval**:
  - **Appended no earlier than:** the time of the last **`BEACON` record before it in the same chain** (§8.5). This bounds when the record was **appended** to the chain, not when the frame was observed, and payload content could still have been prepared in advance. Reports say both.
    - Frames observed before their append, because of buffering or batching, are recognisable: a local record whose `ts_mono` is earlier than the receipt of the preceding beacon is flagged `observed_before_beacon`, and its bound is reported as the beacon before that.
    - Ear frames are bounded by the beacons **inside the ear's own signed chain** (§8.6), never by beacons in the daemon's chain.
  - **Not later than:** the TSA `genTime + accuracy` of the first anchor covering the record. Accuracy comes from the token's `accuracy` field, or from the ETSI EN 319 421 policy (§8.7).
  - Rekor provides public transparency, not time.
  - Reports state the interval per record range, never a single point in time.
- **Seizure and coercion:** §10.2. **Procedural:** physical security, competence, legal authority.

### 8.2 Master switch and two-person control
States: `OFF` → `ARMING` → `ON` → `DISARMING` → `OFF`, plus `SUSPENDED`.

**While ON, the whole instance is passive** (cl. 7.2, 5.4.4):

| Component | While ON |
|---|---|
| Evidence dongle | passive capture (§4) |
| Monitor BLE adapter | **powered off** (`Adapter1.Powered=false`, read back): a powered adapter answers BR/EDR page and inquiry scans. Monitor views show "paused by evidence mode" |
| Ear and evidence dongles (HCI user channel) | invisible to mgmt, so controlled over HCI by `bw-hci`: `HCI_Reset`, passive LE scan only, **`Write_Scan_Enable` never sent**; `HCI_Read_Scan_Enable == 0x00` (no page/inquiry scan) checked and logged at ARMING and every 60 s; a mismatch → `SUSPENDED` |
| Other adapters on ears | **powered off** (`Adapter1.Powered=false`, read back); paused ears' adapters powered off too |
| Linux ears | must capture passively with their own dongle (`bw-hci`). Ears with active discovery only are **paused** and listed |
| Uplink | **Ethernet or cellular only** (D10). The uplink is a **declared emitter**, listed in reports and Annex B; cellular is declared with its band |
| Wi-Fi | RX-only monitor interface on a radio **not used for the uplink**; managed-mode scanning (probe requests) stopped; host Wi-Fi client off |
| Meshtastic nodes | connected over **serial only** (2.1 also uses TCP, `meshlog.py:177`, which makes the node transmit on Wi-Fi); `bluetooth.enabled=false` and Wi-Fi off; **remote admin disabled** (`admin_channel_enabled=false`, no admin keys) and **`lora.tx_enabled=false`**, both set and **read back at ARMING and at least every 60 s** while ON. Order at ARMING: **set → node reboots → read back**; the expected reboot is part of ARMING. Afterwards a change or an unexpected node reboot → `SUSPENDED`. Mute roles only stop forwarding; the node would still send NodeInfo, position, telemetry and replies. If it can't be set, the node is disconnected and listed |
| MeshCore | serial only; a no-TX setting with remote administration and Bluetooth disabled, set and read back every 60 s, if the firmware offers both (confirmed in P0). Otherwise the node is **disconnected** (adverts off still answers requests and sends ACKs) |
| SDR | receive only (already) |
| mDNS (LAN) | active queries stopped |
| ESP32 | excluded |
| Monitor DB | receives nothing from evidence sensors |

**Two-person rule:**
- ARMING, DISARMING, `EPOCH`, leaving `SUSPENDED`, and key enrolment need a **DEFR card signature plus a countersignature** from a second person (DES or assessor, with their own card).
- Solo operation is possible only if the case records a justification. Every report shows "single-person" for that case.

**ARMING:**
1. An open case with a legal basis (§8.3).
2. **Preflight:**
   - dongle owned (§4)
   - swap off or encrypted
   - core dumps off
   - disk space
   - passive configuration of every component above applied and **read back**
   - **TPM 2.0 present**; platform hierarchy either disabled for this boot or held by firmware (non-empty platformAuth, usual on x86); owner and lockout auth set (§8.8); refused otherwise
   - `AutoEnable=false` in `main.conf` and bluetoothd started after it (§4)
   - uplink is Ethernet or cellular (D10)
   - all assigned share holders' cards attested, n ≥ 3 (D7, D9)
3. **Selfcheck:**
   - a **TPM2_Quote** over the IMA measurement log, recorded in `MODE_ON` (and on every resume). `bluewatch verify` checks:
     - the **attestation key's provenance**: EK certificate chained to the TPM vendor CA, and AK credential activation (MakeCredential/ActivateCredential) recorded at enrolment
     - **freshness**: qualifyingData = SHA-256(domain tag ‖ canonical CBOR of the `MODE_ON`/`RESUMED` record **with the quote field set to a fixed placeholder** ‖ previous chain head). Exact encoding in `docs/formats/`, with a test vector
     - on x86: PCRs 0–9 (IMA `boot_aggregate`) against the expected values for that host, recorded at enrolment; on Pi there is no measured boot, so the label is **kernel-reported**
     - the measured daemon and helper hashes appear in the published validation report
   - test vectors; data tables pinned
   - the quote needs the TPM driver built into the kernel, so IMA sees the TPM (P0 spike). If the stock kernel can't do it, BlueWatch ships a kernel config with `tpm_tis_spi` built in; failing that, reports mark the build as **self-reported, not attested**
4. Clock (§8.6).
5. Anchors reachable (TSA, Rekor, drand).
6. A signed `MODE_ON` record (with countersignature): case, people, time, place, reason, preflight, selfcheck, clock, inventory, config digest. Capture starts **immediately**.

If any step fails, the switch stays `OFF`.

**DISARMING:** seal, anchor, `MODE_OFF` (signed and countersigned), verify chains, restore components.

**`SUSPENDED`** (no capture, held data intact, banner shown) is entered when:
- the re-check after a reboot or crash fails
- anchoring is unavailable beyond the window
- an integrity disagreement occurs
- clock trust is lost
- drand unreachable for more than 10 min (the lower time bound would otherwise widen without limit)
- a component leaves passive configuration (e.g. a mesh node re-enables relaying)

Leaving `SUSPENDED`:
- **Pre-authorised resume policy:** signed and countersigned **at ARMING**, so unattended deployments survive routine outages. Under it, the instance resumes **by itself** when the cause clears, if all of these hold:
  - the cause is one of: anchoring outage, drand outage, clock loss, or a daemon/helper crash **without** a host reboot (same `boot_id`). The unlocked at-rest key is kept in the **persistent keyring of the `bluewatch` user** (`keyctl_get_persistent`, linked explicitly by the daemon at start so it is possessed; possessor-only permissions; the unit sets `KeyringMode=shared`; minimum kernel 5.3, where the user keyring no longer disappears with the uid's last process; persistent-keyring expiry set above the 6 h policy limit), so it survives a daemon restart but not a reboot. P0 test: `kill -9` the daemon, systemd restarts it, the key is readable; `bluewatch lock` and DISARMING revoke it. Root could already read daemon memory, so this adds no exposure
  - the suspension lasted ≤ 6 h (configurable, maximum 24 h)
  - selfcheck (with a fresh TPM quote), preflight and clock pass again
  - **every chain head still extends its last anchored head** (checked before capture restarts)
  - at most 3 automatic resumes per 24 h

  Each automatic resume writes `GAP` + `RESUMED` records referencing the policy, and reports list them.
- **Host reboot (D8):** never resumed automatically, on any hardware. After a reboot the at-rest key is locked (§8.8). Resuming needs **two card holders**: one card unlocks the at-rest key together with the TPM, and the second countersigns the resume record with the fresh quote.
- **Other causes, or outside the policy:** integrity disagreement, a component leaving passive configuration, or any condition beyond the policy limits need a signed and countersigned record with the cause and the resolution.

**Weakening settings** are refused while ON. An override is a signed `CHANGE` record.

**Interfaces:** `/api/v1/forensic` (state, read-only for web), SSE `forensic_state`, CLI and desktop for card actions (signing surfaces §6), metric gauge.

### 8.3 Cases
- **Fields:** UUID, title, authority, legal basis, purpose, jurisdiction profile, DEFR/DES, **expiry**, minimisation filters, briefing notes.
- **One capturing case per instance (documented restriction):** no commingling. Overlapping investigations need separate instances and dongles.
- **Multi-site cases:** each site runs its own session (own chains and anchors). The bundle carries each site's roots separately, with no merged root; reports say so.

### 8.4 Capture formats
| Source | Format |
|---|---|
| BLE (dongle, also on ears) | pcapng `HCI_H4_WITH_PHDR` (201), §4 |
| Wi-Fi | pcapng radiotap (127), RX only |
| rtl_433 | JSONL `bw-raw/rtl433 v1` |
| Mesh / LoRa | JSONL `bw-raw/mesh v1` |
| Linux ears | the ear's signed frames, wrapped with signature + seq |

Specs live in `docs/formats/`.

### 8.5 Integrity (hash layer, over plaintext)
- **Record:** `h_i = SHA-256("bw.rec.v1" ‖ CBOR_canonical{prev, seq, ts_utc, ts_mono, boot_id, sensor_id, payload})`. Computed over **plaintext**, one chain per sensor, head written in the same transaction.
- **`BEACON` records:** the latest verified drand round is written into **every sensor chain** every 30 s and at every segment start, hashed like any other record. Each records the local `ts_mono` at which the round was received. Missing beacons are recorded as `GAP` records; more than 10 min without drand → `SUSPENDED` (§8.2).
- **Segment** (per sensor, 5 min or 64 MB): a Merkle tree over the record hashes. The manifest holds the root, first and last head, record count, and the SHA-256 of the **plaintext** canonical segment serialisation. It is signed with the device key.
- **Session root:** a Merkle tree over the segment-manifest hashes.
- **Encryption is a separate layer below** (§8.9). Hashes never depend on ciphertext, so re-encryption for export doesn't change them.
- **No floats** in hashed or replayed data: fixed-point values with explicit units. SHA-256 and canonical CBOR with domain tags.

### 8.6 Clock
- **Sources:** chrony with NTS, or GPS + PPS agreeing with NTS within 50 ms. GPS alone is refused.
- **Thresholds:** arm only within |offset| ≤ 100 ms. Records go `clock_untrusted` beyond 1 s. More than 5 min untrusted → `SUSPENDED`.
- **Self-reported values** are recorded as claims. Time trust comes from the interval (§8.1).
- **Ears:** NTS required. The daemon pushes drand rounds to its ears, and **each ear verifies the BLS signature itself** against the pinned drand chain key before writing it as a `BEACON` record **into its own signed chain**. A daemon can withhold rounds but can't forge them. Frames an ear buffered during an outage keep bounds from the ear's chain. An ear without a verified beacon for **more than 10 min** is excluded from the case (paused, listed, custody record), like the ear clock rule. `bluewatch verify` checks the beacons in ear chains too.
  - A frame whose ear offset is over 1 s is recorded as `clock_untrusted`.
  - An ear with more than 5 min of untrusted clock is **excluded from the case** (paused, listed, a custody record written). Its later frames don't enter the case chain.
- **No RTC on Pi 3:** no arming or resuming until synced.

### 8.7 External anchoring (D2)
**Anchor preimage, per anchor:**

`A = SHA-256("bw.anchor.v1" ‖ CBOR{instance_id_hash, seq, beacon: {drand round, signature}, rekor_checkpoint: {origin, size, root}, session_root, heads: [(sensor_id, head)]})`

- **Beacon in the anchor:** the latest verified **drand** round and Rekor checkpoint. They prove only when the anchor was formed. The per-record lower bound comes from the `BEACON` records **inside the chains** (§8.5).
- **The preimage is private.** It contains plaintext chain heads and identifiers and stays in the case store and bundle. Only `A` and a signature become public. No HMAC blinding: the preimage is never published.

**Two anchors:**

| Anchor | What is submitted | Cadence | Purpose |
|---|---|---|---|
| RFC 3161 TSA | `A`, with nonce and `certReq=true`; the response is checked for nonce, digest and policy. Accuracy comes from the token's `accuracy` field. **The only exception** is a token issued under the ETSI EN 319 421 policy OID `0.4.0.2023.1.1` (best-practices time-stamp policy, which mandates ≤ 1 s); for it, 1 s is assumed and recorded in `ANCHOR_ENROLLED`. Any other TSA without the field is refused | every **5 min** while new data exists, at every seal, at `MODE_OFF` | upper time bound; integrity anchor; **max unanchored window = 5 min** |
| Sigstore Rekor (v2, hashedrekord) | `A` signed with a **fresh ECDSA P-256 key per entry** | every **30 min** while new data exists, and at **session seal** (DISARMING or an explicit case seal; per-sensor segment seals are covered by the next 5-min TSA and 30-min Rekor anchor) and `MODE_OFF`. **No idle heartbeat.** At most 48 entries a day per instance, enforced by a **hard rate limiter** with a test | public, independent **existence anchor**. **No fork detection** (D5) |

**Unlinkability and its limits:**
- Each Rekor entry uses a new key. The certificate chain (per-entry key ← per-case anchoring key ← device key) lives only in the bundle.
- The public sees unrelated keys and digests. **The submitting IP and its timing remain visible to the log operator and the TSA.** The DPIA states this, and an optional egress proxy can be configured.
- The instance custody chain (§8.9) is anchored the same way, with fresh keys per entry, so it is not linkable through a long-lived key.

**Rekor specifics:**
- Endpoints and log keys come from Sigstore's **TUF `signing_config` / trusted root**, never a hard-coded URL. Shard rotation is handled.
- Inclusion proofs are verified. Checkpoints are stored and checked for consistency (from tiles) with the last stored checkpoint. Production checkpoints already carry witness cosignatures (S11); they are stored. Split views are claimed detectable **only once Sigstore publishes its witness trust policy (M-of-N) in TUF**, and only against that policy; until then no split-view claim is made (ADR-018).
- Checkpoints are used only to verify this case's own inclusion proofs. Entries are unlinkable by design, so the log is **not** used to look for other chains (D5).
- **P0 task:** confirm acceptable use and volume with the Sigstore public-good operators (there is no SLA). If refused: two independent TSAs, with no public log, under a new ADR.

**Trust bootstrap:**
- The Sigstore trust root comes via TUF, pinned in the release.
- The TSA chain is configured by an admin.
- The drand chain key is pinned in the release.
- A DEFR confirms all three at enrolment, with an `ANCHOR_ENROLLED` record signed and countersigned with cards.

**TSA selection:** P0 surveys real tokens from candidate TSAs (qualified eIDAS and others) for the `accuracy` field, policy OIDs and rate terms. At least **two qualifying TSAs** (primary + fallback) must be named before E4.

**Outage:** retry, then a fallback TSA. Beyond the window, the switch goes to `SUSPENDED` with an `ANCHOR_GAP` record. A Rekor outage alone does not suspend; it is recorded, and the time bound still comes from the TSA.

**Integrity disagreement** (a proof or consistency failure, or a head that doesn't extend the last anchored head): `SUSPENDED`, an alarm, then a signed and countersigned `EPOCH` record that references the last good anchor and the conflict. Reports list epochs and alarms.

**Long-term validation:**
- At stamp time, the TSA certificate chain plus **OCSP/CRL responses** are captured and stored.
- **Re-timestamping** (an RFC 4998-style evidence record) is scheduled before the TSA certificate or the algorithm expires. A yearly job, `bluewatch renew-timestamps`, records an `ANCHOR_RENEWED` custody event.
- Bundles carry the full validation data.

### 8.8 Keys
| Key | Type | Where | Lifecycle |
|---|---|---|---|
| Instance at-rest key | 256-bit | **two halves, both needed:** one sealed in the TPM (binds the key to this device), one wrapped to each DEFR/DES card's ECDH key. Derived as HKDF(TPM half ‖ card half). Locked after every reboot until a card holder unlocks it (D8). A seized device can't unlock it without a card; a stolen card can't without the TPM | rotated by re-wrapping |
| Keystore key | 256-bit | **owner-created TPM NV index** (no `TPMA_NV_POLICY_DELETE`, which would need the platform hierarchy). Read and write need the index authValue, derived from the unlocked at-rest key; deletion needs owner auth, which is also only available after an unlock | replaced by a new owner-created NV index at every disposal; the old index is undefined with owner auth. Whether the chip physically erases the old bytes is **not** claimed |
| TPM hierarchy | — | Pi: at every boot a root one-shot unit runs `TPM2_HierarchyControl` to **disable the platform hierarchy**. x86: firmware normally holds a random platformAuth; accepted as is. Owner and lockout auth are random values wrapped by the at-rest key. **Stated limit:** on a Pi, anyone who boots other media (or code that runs before the one-shot) has the platform hierarchy and can `TPM2_Clear`. That destroys the TPM half, the keystore key and the device key: a **denial of service, not a disclosure**. Case data is recovered from backups through the escrow (§8.9) and the event is visible as a broken instance chain | set at enrolment |
| Device signing key | Ed25519 | wrapped by the at-rest key | enrolment signed and countersigned with cards and anchored; compromise → revoked **from the last known-good anchor onward**, later segments flagged |
| Per-case anchoring key | Ed25519 | wrapped by the case DEK, certified by the device key | lifetime = case |
| Per-entry Rekor key | ECDSA P-256 | ephemeral, certified by the per-case key | one entry |
| DEFR / DES / assessor key | Ed25519 or P-256 signing + ECDH decryption subkey, **generated on an attestable OpenPGP card** (D9); the attestation certificate is checked at enrolment, so no off-card copy exists | card | enrolled by an admin with in-person fingerprint check, signed and countersigned; **revocation list** in the anchored instance chain |
| Case KEK | 256-bit, one per case | in the **case keystore**: a file encrypted under the keystore key (TPM NV), excluded from backups. **Escrow (D7):** 2-of-n Shamir shares of the KEK, each wrapped to one assigned DEFR/DES card's ECDH key, stored in a separate **unencrypted per-case escrow file** (shares are already card-wrapped) that **is** backed up. Not in the case store, which needs the KEK to open | destroyed at disposal (§8.9) |
| Case DEK | 256-bit | stored only **wrapped by the case KEK** | destroyed with the KEK |

### 8.9 Custody, audit, encryption at rest, disposal
- **Custody events:**
  - Kinds: `IDENTIFIED`, `ACQUIRED`, `SEALED`, `ANCHORED`, `ANCHOR_RENEWED`, `VERIFIED`, `CHECKED_OUT`, `CHECKED_IN`, `COPIED`, `EXPORTED`, `TRANSFERRED`, `IMPORTED`, `CHANGE`, `GAP`, `EPOCH`, `SUSPENDED`, `HOLD_RENEWED`, `DISPOSED`, `KEY_ENROLLED`, `KEY_REVOKED`, `ANCHOR_ENROLLED`, `ANCHOR_GAP`.
  - Each event carries the actor's **card signature**, and a countersignature where §8.2 requires one.
- **Two chains, both anchored per §8.7:**
  - **Case chain:** in the case store.
  - **Instance chain:** keys, enrolments, revocations, `DISPOSED` tombstones, the audit trail and the **misuse audit** (§10).

  SQLite triggers only guard against accidents.
- **Encryption at rest (ADR-011):** the case DEK (unwrapped through the case KEK) → HKDF →
  - the **SQLCipher raw key** (case DB, WAL, journals)
  - the **segment key**: XChaCha20-Poly1305 in the STREAM construction (online AE: nonce prefix + chunk counter + last-chunk flag), 64 KB chunks, each holding whole records. from the maintained RustCrypto `aead-stream` crate (`StreamBE32`), decided in P0 spike S09 (ADR-011)

  **Crash mid-segment:** recovery keeps every chunk that authenticates, discards the partial chunk, seals the segment as `truncated`, and writes a `GAP` record with the missing range. A missing final-chunk flag means "unsealed", which is always reported and never treated as complete.
- **Controls beyond encryption at rest:**
  - `temp_store=MEMORY`
  - swap off or encrypted
  - no core dumps
  - no evidence data in the monitor DB
  - `Cache-Control: no-store`
  - no browser storage on evidence pages
  - replay output written to an encrypted working store

  Memory, the screen and manual copying are out of scope.
- **Hold:** until case expiry; renewal is an explicit event.
- **Recovery (D7):** if the device or its SD card is lost, any **two** share holders reconstruct the KEK from the escrow file in a backup, then the DEK. Recovery is a signed and countersigned custody event. This satisfies preservation (27037 cl. 5.4.5, 6.9) without a single point of loss.
- **Escrow gate:** a case can't capture unless it has **n ≥ 3 share holders with attested cards**. Solo operation still needs three escrow holders.
- **Disposal = crypto-shredding:**
  1. Destroy the case KEK: rewrite the keystore without it under a **new keystore key in a new TPM NV index**, then undefine the old index. Old keystore copies on flash or in the ext4 journal are useless without the old NV key.
  2. **Retire the escrow:** share holders rotate their card's decryption subkey in a disposal ceremony (on-card generation, new attestation, `KEY_ENROLLED` signed and countersigned). The desktop app first re-wraps, to the new subkey, each holder's shares for the **other, live** cases **and the holder's copy of the at-rest card half** (§8.8), so the holder can still unlock the host.
  3. Write a `DISPOSED` tombstone, signed and countersigned, to the instance chain.

  **When disposal is complete:** with a 2-of-n escrow, the escrow is dead as soon as **at most one** holder still has the old subkey. Disposal is therefore complete after **n − 1** rotations. If that isn't reached within a **hard deadline** (default 30 days, set from the case's legal requirements), the backup operator **prunes** every snapshot containing the case store or escrow file (restic `forget`/`prune` by the repository owner), and the prune is recorded. Reports show "pending" with the deadline until then.

  **Remaining risk, stated:** shredding means the data is irrecoverable **unless the keystore key, the keystore or the KEK was copied while the system was running and unlocked**. Before disposal completes, two holders acting together could still recover the case from a backup.
  - **Public anchors remain:** the Rekor and TSA digests are permanent but reveal nothing without the destroyed preimage. The DPIA states this.
  - **Exported bundles** are outside the operator's control.

### 8.10 Export, transfer, import, replay
- **Bundle (one mechanism):** the case content is **decrypted and then encrypted as a whole for the recipient with age (X25519)**. The case DEK is never exported.
  - **Content:**
    - raw segments
    - manifests
    - anchors with preimages, TSA tokens, OCSP/CRL, Rekor entries with inclusion proofs and cosigned checkpoints
    - drand rounds
    - custody and audit extracts with card signatures
    - public keys and enrolment records
    - session header (decoder build hash, pinned data-table hashes)
    - validation report reference
    - IRKs when disclosed (with an `EXPORTED` event naming them)
    - **Annex B report**
  - Export is a signed custody event.
- **Annex B content:**
  - authority
  - DEFR authorisation, training and qualifications
  - purpose
  - actions taken, and who did what and when
  - custody
  - items acquired and excluded
  - methods and tools (build hash, validation report, measured capture-loss rate for the hardware set)
  - anchoring providers, **time intervals** (appended-no-earlier-than / not-later-than), the 5-min tamper window, the statement that anchors prove existence, not genuineness, and that **forks are not detected**
  - boot verification status and every automatic resume
  - epochs, alarms and gaps
  - single-person or two-person operation
  - **attribution limits:** random and rotating MACs, RPAs without IRKs, no SCAN_RSP. A MAC is not a person or a device owner.
  - export scope and shredding limits
  - optional expert-witness acknowledgement and court order reference
- **Verify before analysis** (27042 bridge): `bluewatch verify` checks:
  - hashes over plaintext
  - device signatures
  - card signatures and countersignatures
  - TSA tokens with stored validation data
  - Rekor inclusion and checkpoint consistency
  - drand rounds

  Analysis and export refuse an unverified case. Receivers record `IMPORTED` + `VERIFIED`.
- **Replay:** pinned decoder build and tables; digest over a canonical export (sorted CBOR, fixed-point); must match on aarch64 and x86_64. Without the IRKs, the report says RPA resolution can't be replayed.

### 8.11 Support matrix
**E** = enforced, **R** = recorded, **P** = procedural.

| Clause | Requirement | BlueWatch | Type | Test |
|---|---|---|---|---|
| 5.1 | prioritisation | case intake fields | R | `case_intake_required` |
| 5.2 | relevance, reliability, sufficiency; validated processes | justifications; selfcheck gate; audit | E/R | `arming_requires_selfcheck` |
| 5.3.1 | sufficiency | observed vs in-scope totals; capture-loss rate | R | `sufficiency_report_snapshot` |
| 5.3.2 | auditability | anchored audit chain; `assessor` role | E | `audit_chain_verifies` |
| 5.3.3 | repeatability | cross-architecture replay | E | `replay_digest_cross_arch` |
| 5.3.4 | reproducibility | open formats with specs | E | `pcapng_tshark_parses` |
| 5.3.5 | justifiability | mandatory justifications | E | `justification_required` |
| 5.4.1 | minimise handling; account for changes | read-only originals; signed `CHANGE`/`EPOCH` | E | `original_never_opened_rw` |
| 5.4.2 | identification, volatility | inventory with serials; volatility class per source | R | `inventory_snapshot` |
| 5.4.3 | collect vs acquire | item records; exclusions with reasons | R/P | `exclusion_needs_reason` |
| 5.4.4 | least intrusive | **whole-instance passive** (§8.2), read-back verified | E | `on_state_all_passive` (HIL: zero scan requests and no BR/EDR responses from dongle, monitor adapter and ears; mesh muted) |
| 5.4.5 | preservation, confidentiality | chains, anchors, encryption at rest, holds | E | `tamper_detected`, `case_data_encrypted_at_rest`, `no_evidence_in_monitor_db` |
| 6.1 | chain of custody | card-signed case + instance chains | E | `custody_signatures_verify` |
| 6.2, 6.9 | site, packaging, transport | checklists | P/R | — |
| 6.3, 6.4 | roles, competence | roles, cards, two-person rule | E/R | `two_person_rule` |
| 6.5 | reasonable care | preflight; watchdog seals | E | `fault_power_cut_truncated_seal` |
| 6.6 | documentation, clock, identifiers | clock claims + time intervals; serials | E/R | `time_interval_bounds` |
| 6.7 | briefing | notes in case | R/P | — |
| 6.8 | prioritise volatile data | capture starts at the end of ARMING. Live radio data is the most volatile, so nothing is "collected later". The order of sensor start-up is recorded | R | `capture_starts_at_mode_on` |
| 7.2 | no pairing-changing devices; live acquisition | whole-instance passive; no GATT, no TX | E | `radio_guard_blocks_tx` |
| Annex B | transfer docs | generated per bundle, including attribution limits | E | `annex_b_snapshot` |
| 27041 | tool validation | release validation report with capture-loss method | R/P | release checklist |
| 27042 | verify before analysis | verify gate | E | `analysis_requires_verify` |

### 8.12 Validation dossier (`docs/iso27037/`)
- **Per release and per hardware set** (Pi 3/4/5 + listed dongles), bound to the reproducible daemon binary hash. Reproducibility is claimed for the daemon only.
- **Capture-loss method:**
  - A reference link-layer sniffer on all three advertising channels, side by side with the device under test.
  - A controlled set of beacons at known intervals and powers, at three distances, plus a real-environment hour.
  - Reports loss rate per channel and PHY, with confidence intervals and the controller's filtering effects.
  - The scripts and raw data are published with the report.
- Known limits, SOP template, Annex A checklist, DPIA, threat and misuse models, format specs.
- The legal templates are reviewed externally before v3.2.

---

## 9. Privacy and GDPR

- **The operator is the controller.** Passive capture of third parties often has no valid legal basis. The household exemption fails with federation or sharing, and some EU states apply telecom secrecy (ePrivacy Art. 5).
- **First-run wizard:** a legal-basis decision tree (docs). It records purpose, basis and jurisdiction, and requires acknowledging that legal review is needed before federation or evidence mode.
- **Defaults:**
  - minimisation on, federation off
  - raw sightings 30 days
  - minute rollups 90 days
  - hour rollups 1 year
  - inactive unknown devices removed after 90 days
- **Pseudonymisation:** keyed hashes (HMAC, monthly salt) in exports and federation. The docs call this pseudonymisation.
- **Data subject requests:** Art. 11 (subjects mostly can't be identified; they may supply their own MAC or IRK). Monitor data can be searched, exported and deleted. Case data is kept under Art. 17(3)(e) with the claim recorded.
- **Anchors:** public digests are personal data **for the controller**, who holds the preimage, but not identifying to others (relative approach, CJEU *SRB*, 2025). They are permanent; the DPIA covers this together with submission metadata (IP, timing).
- **Recipients and transfers:** TSA, Rekor, drand, NTS servers, ntfy, WiGLE (§10.3) are listed in the DPIA with transfer assessments.

---

## 10. Misuse, operator safety, outbound connections

### 10.1 Misuse (stalking)
The capabilities that enable following one person are watchlists, arrive/leave alerts, identity merges, RPA resolution with IRKs, and the 24-hour replay.

**The operator is usually the only admin**, so in-app limits are **not** a control against them. The design aims at **accountability and friction**, and states the remaining risk:
- **Built-in limits in signed releases:** at most 25 active watches, expiry ≤ 90 days, a reason required. Raising them needs a custom build, which no longer matches a published validation report and shows as "modified build" in About, in exports and in evidence reports.
- **Misuse audit** in the **hash-chained instance chain:** watches, alerts, merges, IRK imports, replays of one device. In monitor mode (and in all of v3.0) it is **hash-chained only**: an operator with root can delete or rewrite it undetectably. It becomes tamper-evident only once evidence mode anchors the instance chain (v3.2). Exports and site federation carry an "audit summary" header.
- **IRK import:** a warning, a declaration of ownership or consent, audited, encrypted, never returned by the API.
- **Federation:** watches and IRKs **never** leave the instance.
- **Remaining risk, documented:** a determined sole operator with a custom build can stalk. BlueWatch cannot prevent that. It can only make it visible in anything that is shared.

### 10.2 Operator safety
- **Seizure:** keys are never stored unwrapped. `bluewatch lock` (CLI and tray) drops the at-rest key and DEKs from memory, revokes the keyring copy (§8.2) and stops capture. On evidence hosts, unlocking needs the TPM **and** a DEFR/DES card (§8.8); monitor-only hosts use the keyfile provider (ADR-024). Case data can also be recovered by two share holders (§8.9).
- **Sources:** briefing notes and authority fields are encrypted case data. A minimal-attribution guide is in the docs.
- **Coercion:** out of scope for software. No duress codes or hidden volumes, which would weaken the evidential claim.

### 10.3 Outbound connections (complete list, all via the outbound policy module)
| Destination | When | Default | Can be disabled |
|---|---|---|---|
| Update check (TUF repo) | daily | on | yes |
| NTS / NTP servers (chrony) | always | on | no for evidence mode |
| ACME CA | certificate renewal, if ACME is configured | off | yes |
| ntfy | notifications, if configured | off | yes |
| WiGLE | vendor lookup, if configured | off | yes |
| Site federation | if configured | off | yes |
| OUI table refresh | weekly, if enabled; never while ON | off | yes |
| RFC 3161 TSA, Rekor, Sigstore TUF, drand | evidence mode only | off | not while ON |

No telemetry. An optional egress proxy is supported for all of them.

---

## 11. Known issues in Python 2.1 — not to be reproduced

Python is not patched. Parity tests exclude these explicitly.

| # | Issue (2.1) | Where | Rust design |
|---|---|---|---|
| S1 | salted single SHA-256 passwords | `webapp/server.py:131,232` | argon2id; reset at import |
| S2 | no login rate limit | `server.py` | §6 |
| S3 | in-memory sessions, never purged | `server.py:264,435` | §6 |
| S4 | over-the-air strings via `innerHTML` (~98 uses vs ~83 escapes) | `webapp/templates.py` | Leptos escaping; CSP |
| S5 | no CSRF protection / cookie flags | `server.py` | §6 |
| S6 | secrets and IRKs in plaintext | `db.py` | at-rest key provider (ADR-024) |
| S7 | UI + metrics on 0.0.0.0 over HTTP | `daemon.py:131`, `prometheus.py:93` | §6 |
| C1 | naive local `datetime.now()` | many | `UtcMs` |
| C2 | unsupervised `create_task` | `daemon.py` | supervisor |
| C3 | broad `except Exception` | several | principle 4 |
| C4 | ad-hoc migrations | `db.py:700–734` | refinery |
| C5 | interpolated SQL identifiers | `db.py` | static SQL |
| C6 | connection per call | `db.py` | single writer |
| C7 | active scanning only; GATT to strangers; ears active | `scanner.py`, `active_scan.py`, `ear_agent.py` | §4, §8.2 |
| M1 | watchlists with no audit, expiry or limit | watch features | §10.1 |
| D1 | mDNS `hap-category:` scan iterates a `set`: with two conflicting categories the type depends on `PYTHONHASHSEED` | `classifier.py:classify_mdns` | first category in input order wins; no golden case has two |
| D2 | `int(s, 16)` accepts non-ASCII decimal digits (`"٣٠٨٠"` → 0x3080) in UUID and MAC fields | `classifier.py:_short_uuid`, `is_randomized_mac` | ASCII hex only |
| D3 | `OperatorWatch.feed` raises on a NaN or infinite RSSI (`int(round(x))`) | `lorawan.py` | hit reported without RSSI |
| D4 | a protobuf length-delimited field read as a varint (`bytes(n)` on an int) makes a name of `n` NUL bytes, and raises `MemoryError`/`OverflowError` out of the decoder for a large `n` | `lorasniff.py:MeshtasticDecoder` | the field counts as empty |
| D5 | `upsert_device` merges service UUIDs through `set()`: the stored order, and the classification that reads it, depend on `PYTHONHASHSEED` | `db.py:upsert_device` | first-heard order; the store exporter pins 2.1's `set` to that order |
| D6 | `upsert_device` returns the row read before `_refresh_auto_type`, so the caller sees the previous automatic type | `db.py:upsert_device` | returns the row after the refresh |
| D7 | the same IRK can be added twice, under two labels (the newest label wins) | `db.py:add_irk_key` | refused (`DuplicateIrk`), by a keyed tag |
| D8 | a merge or unmerge by hand keeps the old `identity_link_method` (an IRK-linked address merged by hand still reads "irk") | `db.py:merge_devices_into_identity`, `unmerge_device` | cleared: the link is by hand; the store exporter pins 2.1 to that |
| D9 | a blank vendor, name or type set by hand is stored as `""` | `db.py:set_device_vendor` and setters | stored as NULL |
| D10 | device search text goes into `LIKE` unescaped, so `%` and `_` act as wildcards | `db.py:_build_device_query_filters`, `search_devices` | matched literally (`ESCAPE`) |
| D11 | `search_devices` over a time range leaves devices with equal sighting counts in no defined order | `db.py:search_devices` | ties by address; the store exporter pins 2.1 to that |
| D12 | groups nest to any depth, a group can be its own parent, and a taken name raises a bare `IntegrityError` | `db.py:create_group`, `update_group` | one level only, checked; `Invalid` errors |
| D13 | open alerts with the same last-seen time come in no set order | `db.py:get_open_type_alerts` | ties by newest alert first |
| D14 | mesh nodes, links, telemetry, positions and hits with the same time come in no set order; a hashtag over 40 characters is checked for repeats before it is cut, so two can end up the same | `db.py:get_mesh_*`, `set_mesh_settings` | ties by key; repeats checked after the cut |
| D15 | sub-GHz band buckets, band events, readings and hits with the same time come in no set order (a `LIMIT` can cut ties at random); readings and hits are pruned at most hourly, so expired rows can still be read | `db.py:get_rf_*`, `save_rf_reading`, `save_rf_hit` | ties by key; every save prunes |
| D16 | local wall-clock times are stored without their offset: a time in the repeated hour when the clocks go back cannot tell which pass it was, and hourly presence keys are local hours, which are not UTC hours in zones off by a fraction of an hour | `db.py` (every `datetime.now().isoformat()`), `hourly_seen` | `bluewatch-import` reads such a time as its first pass (Python's `fold=0`), except sightings and mesh messages, which 2.1 wrote in time order: one reads as its second pass once the row imported before it is already past the first pass; hourly presence is rebuilt from the imported sightings in UTC hours, plus 2.1's own hours mapped to the UTC hour they start in |

---

## 12. Quality gates

### 12.1 PR gate — blocking, ≤ 15 min
- `cargo fmt --check`, `taplo`, `leptosfmt --check`, `typos`
- `clippy -D warnings` with a curated deny list: `unwrap_used`, `expect_used`, `panic`, `todo`, `dbg_macro`, `print_stdout`, `indexing_slicing` + `arithmetic_side_effects` (decoders), `let_underscore_must_use`, `cast_possible_truncation`, `float_arithmetic` (evidence and replay)
- rustc: `unsafe_code = forbid` (except `bw-hci`), `missing_docs` on `bw-model`/`bw-client`, `unused_crate_dependencies`
- `cargo-deny` + dependency-direction check
- `cargo nextest` (unit, bounded property, integration) + doctests
- Fuzz smoke 30 s per touched decoder or parser (including TSA/CMS and Rekor responses)
- `wasm-bindgen-test`; Playwright Chromium smoke
- Coverage may not drop; floor 80 % on `bw-model` (ADR-027), `bw-decode`, `bw-store`, `bw-ui-core`, `bw-anchor`, `bw-evidence`, `bw-core` and `bw-radio-ble` (ADR-029)
- Per-route size budgets, OpenAPI diff, migration tests

### 12.2 Nightly — non-blocking, triaged within 48 h
- **Fuzzing:** long runs of all targets.
- **Browsers:** Playwright Chromium + Firefox, plus axe.
- **Build matrix:** `cargo-hack` powerset; cross builds; Tauri desktop bundles.
- **Supply chain:** `cargo-audit`, trivy.
- **Server:** schemathesis.
- **Fault injection:**
  - disk full
  - kill -9 mid-chunk (truncated seal)
  - clock jump
  - SQLite busy
  - ear disconnect
  - TSA, Rekor and drand offline
  - dongle unplug
  - mesh node re-enabling relaying
- **Anchoring against staging:** the Sigstore staging instance and a test TSA.
- **Replay:** cross-architecture.
- **Subject to D4:** loom, iai-callgrind, ZAP.

### 12.3 Weekly / monthly
- **Weekly HIL:**
  - evidence dongle, monitor adapter and ears all passive, LE and BR/EDR (reference sniffer)
  - re-acquire races
  - mesh mute verified on real nodes
  - capture-loss regression
- **Monthly:** `cargo-mutants` report (D4).

### 12.4 Pre-release, blocking
HIL, 72 h Pi 3 soak, install/upgrade, real 2.1 import, reproducible daemon build, SBOM, signed TUF metadata, validation report (v3.2).

### 12.5 Test layout
| Level | Tools | Location |
|---|---|---|
| Unit | nextest, rstest, insta | in-module |
| Property | proptest, proptest-state-machine | `tests/prop_*` |
| Fuzz | cargo-fuzz | `fuzz/` |
| Golden / parity | insta + sandboxed exporter | `tests/golden/` |
| Integration | real SQLCipher, pty serial, fake sensors, virtual smartcard (`vsmartcard`) | `crates/*/tests/` |
| Service / API | `tower::ServiceExt`, schemathesis | `crates/bw-server/tests/` |
| Anchoring | recorded TSA/Rekor/drand fixtures + staging | `crates/bw-anchor/tests/` |
| Replay | canonical digest, two architectures | `tests/replay/` |
| E2E web | Playwright + axe | `e2e/web/` |
| E2E desktop | `tauri-driver` | `e2e/app/` |
| HIL | self-hosted runner | `hil/` |

- **Deferred to v3.1:** WebKit, visual regression, mobile E2E.
- **Bug fixes:** each comes with a test that failed before the fix.
- **Support matrix:** every §8.11 row names a test, checked by a script.
- **Local = CI:** `just pr`, `just nightly`, `just hil`.

---

## 13. Release, updates, rollout, rollback, operations

- **Versioning:** semver; `stable` and `beta`.
- **Update security (ADR-012):**
  - TUF (`tough`) for daemon, ear and `.deb` updates.
  - Root keys offline, on hardware tokens, with two holders; rotation per TUF.
  - Signed apt repository.
  - The Tauri updater key is rotated through a TUF-signed announcement.
  - Ear auto-update is opt-in, verified, with rollback on a failed start.
- **Evidence hardware list (docs):** supported dongles; supported TPM 2.0 modules for Pi (SPI); x86 options; attestable OpenPGP cards (YubiKey class, D9); Ethernet or cellular uplink (D10). Pi 3, 4 and 5 are treated alike: no host gets automatic reboot resume (D8).
- **Artifacts:** static binaries, `.deb`, Tauri bundles, and a Docker image **for monitor mode only**. Evidence mode needs a native install: the HCI user channel needs the USB device, the host network namespace for the HCI socket, and card access.
- **Rollout:**
  1. Beta.
  2. 2-week shadow run next to Python.
  3. Stable.
- **Rollback:** non-destructive import, so Python 2.1 can run on the original DB again; data since cutover is lost to it. Python 2.1 stays installable (not maintained) until v3.3.
- **Backup:** SQLCipher online backup of the monitor DB; ciphertext replication of evidence stores (restic append-only), **never including the case keystore** (§8.8); escrowed KEK shares travel with the case store; `bluewatch verify` after restore. The yearly `renew-timestamps` job (§8.7) is part of operations.
- **Docs (mdBook):**
  - user guide
  - operator SOP
  - API
  - ADRs
  - formats
  - threat, misuse and outbound models
  - DPIA and legal-basis tree
  - minimal-attribution guide
  - capture-loss method
- **Ownership:** §2.13. Bus factor 1, mitigated by ADRs, docs written first, `just` and a documented HIL rig.

---

## 14. Phases and estimate (one developer, serial)

| Phase | Content | Weeks |
|---|---|---|
| **v3.0** | | |
| P0 | workspace, PR gate, ADRs, sandboxed exporter; **spikes**: dongle ownership in the auto-off window with `bluewatch-hci` (§4), **TPM 2.0 on Pi (SPI module): driver built in, IMA quote, hierarchy lock, NV policy**, Pi 3 budget, per-route wasm budget, reproducible daemon build, STREAM crate decision, Meshtastic/MeshCore no-TX, remote-admin, Bluetooth/Wi-Fi-off settings over serial; OpenPGP on-card attestation (YubiKey; search for a second attestable family); **TPM on x86** (firmware platformAuth, PCR 0–9 / `boot_aggregate` checks); **EK certificate present** on each listed SPI TPM module; **TSA survey** (two qualifying TSAs); Sigstore usage confirmation, **including whether Rekor v2 serves witness-cosigned checkpoints** | 7 |
| P1 | `bw-model`, `bw-decode`, fuzz targets | 4 |
| P2 | `bw-store` (SQLCipher), v1 schema, importer | 4 |
| P3 | sensors, `bw-core` (outbound policy), ear agent; Pi 3 soak gate | 8 |
| P4 | `bw-auth`, `bw-server`, misuse controls | 6 |
| U1–U2 | `bw-client`, `bw-ui-core` | 4 |
| U3 | Leptos pages to parity (630 KB / ~145 routes of 2.1 UI), WCAG 2.2 AA | **16** |
| U4 | Tauri desktop (sidecar, native client + channel bridge, pinning flow, tray, updater) | 3 |
| Q | nightly/HIL infrastructure, E2E | 3 |
| D | docs, TUF/apt/signing, release process | 3 |
| R | beta, shadow, cutover | 2 |
| | subtotal 60 wk × 1.3 | **≈ 78 wk (~18 mo)** |
| **v3.1** | mobile (native client + channel bridge, pinning), WebKit E2E, visual regression | 5 × 1.3 ≈ **6.5 wk** |
| **v3.2** | | |
| E1 | master switch, whole-instance passive (monitor stop, ear dongles, mesh no-TX read-back), preflight, cases, roles, two-person rule, pre-authorised resume policy (no reboot resume), TPM hierarchy lock, IMA quote, two-half at-rest unlock | 5 |
| E2 | raw log, chains, `BEACON` records, segments, Merkle, chunked encryption, truncated-seal recovery | 4 |
| E3 | `bw-hci` evidence capture (legacy + extended), radio guard, ear passive capture | 3 |
| E4 | `bw-anchor`: RFC 3161 + CMS validation + OCSP/CRL, Rekor v2 + TUF signing_config + cosigned checkpoints, drand, fallbacks, outage/epoch policy, renew-timestamps | **6** |
| E5 | `bw-card` (OpenPGP card signing, ECDH unwrap, attested enrolment, subkey rotation, revocation), clock trust | 4 |
| E6 | at-rest hierarchy, TPM NV keystore, 2-of-n escrow and recovery, disposal ceremony with card subkey rotation, SQLCipher case stores, holds | 5 |
| E7 | bundles, Annex B, verify/import, cross-architecture replay | 4 |
| E8 | evidence UI pages + desktop card flows | 4 |
| E9 | validation dossier with capture-loss measurements, DPIA, SOP, legal review, HIL evidence tests | 4 |
| | subtotal 39 wk × 1.3 | **≈ 51 wk (~11.5 mo)** |
| **Total** | | **≈ 135 wk (~31 months)**; at 60 % contingency ≈ 166 wk (~38 months) |

---

## 15. Risks

| Risk | Mitigation |
|---|---|
| Dongle ownership races, controller quirks | `AutoEnable=false` + bind in the auto-off window via `bluewatch-hci`; N/N takeover exit criterion (§4); supported dongle list |
| IMA quote not possible with the stock Pi kernel | ship a kernel config with `tpm_tis_spi` built in; otherwise reports say "self-reported build" |
| Share holder unreachable at disposal | complete after n − 1 rotations; hard deadline then backup prune |
| No TSA with usable accuracy | P0 survey; policy-OID accuracy table; two named TSAs before E4 |
| Unattended site stuck in SUSPENDED after a reboot | accepted by D8: two card holders must attend. The resume policy covers routine outages without a reboot; UPS recommended in the hardware list |
| UI rewrite larger than planned | 16 wk budgeted; `bw-ui-core` first; parity checklist; Python remains the product |
| Sigstore public instance refuses or limits use | P0 confirmation; ≤ 48 entries/day; fallback ADR: two TSAs |
| Rekor v2 / TUF client friction | `bw-anchor` built against staging early (E4); recorded fixtures |
| TSA certificate expiry before trial ends | OCSP/CRL capture; yearly re-timestamping |
| Evidence challenged in court | time intervals instead of points; two-person rule; card signatures; measured capture loss; attribution limits in Annex B; external legal review |
| Smartcard availability and UX | D9 may mean a **single vendor** (YubiKey 5); P0 searches for a second attestable family, else the single-vendor risk is accepted and recorded; virtual card in tests; desktop and CLI flows |
| TPM wiped by booting other media on a Pi | denial of service only; escrow recovery from backups; broken instance chain visible (§8.8) |
| Product misused for stalking | §10.1 limits, anchored audit, documented remaining risk |
| GDPR exposure | legal-basis gate, privacy defaults, DPIA, external review |
| Pi 3 too weak | P0 budget; P3 soak gate; Pi 4 minimum for evidence mode if needed (ADR) |
| Update channel compromise | TUF, offline root keys, two holders |
| Bus factor 1 / large scope | ADRs, docs first; full scope kept by decision (D1, D3) |

---

## 16. Next steps

1. Record ADRs 001–024, with D1–D3 as 013–015, D5–D10 as 018–023 and the at-rest key provider as 024; decide D4.
2. Create the workspace, the PR gate and the `justfile`.
3. P0 spikes: dongle ownership on Pi 3/4 (all exit criteria in §4), TPM 2.0 (built-in driver, IMA quote, hierarchy lock, NV policy), YubiKey attestation, mesh over serial, Pi 3 budget, per-route wasm budget, reproducible daemon build, mesh no-TX settings, STREAM crate, TSA survey.
4. Contact the Sigstore public-good operators about the planned use and volume.
5. Sandboxed fixture exporter; port `rpa`, `advdecode` and `classifier` with fuzz targets for the first green parity run.

---

## Appendix A — Review history

- **Rev 1–2:** initial plan; GPUI replaced by Tauri v2 + Leptos.
- **Rev 3:** ISO 27037, master switch, Python issues, quality gates. Review 1: 18 findings.
- **Rev 4:** single consistent text. Review 2: 18 findings.
- **Rev 5:** review 3, 23 findings: dedicated dongle, exact encryption scope, trust roots, misuse section, GDPR gate, TUF.
- **Rev 5.1:** maintainer decisions D1–D3 (mobile kept; TSA + Rekor; evidence mode unconditional).
- **Rev 6:** review 4, 20 findings.
  - **Blockers fixed:**
    - FIDO2 can't sign records or wrap keys, so DEFR keys move to OpenPGP cards (signing + ECDH unwrap); FIDO2 is login-only.
    - The time model becomes an **interval**: drand beacon in the preimage (lower bound), TSA `genTime + accuracy` (upper bound); Rekor carries no time.
  - **Also fixed:**
    - Rekor v2 specifics: P-256 per-entry keys, TUF `signing_config`, cosigned checkpoints, no heartbeat, ≤ 48/day, operator confirmation.
    - Unlinkability limits stated, including submission metadata; instance chain anchored with fresh keys.
    - "Encrypted digests" wording and the HMAC tags removed.
    - Hashes over plaintext, encryption as a separate layer; truncated-seal recovery; one bundle mechanism (age, DEK never exported).
    - Whole-instance passive while ON (monitor adapter, ears, mesh mute, Wi-Fi probes, mDNS).
    - HCI details: no per-adapter ignore, races, duplicate filtering, extended scan.
    - Long-term validation (OCSP/CRL, re-timestamping, nonce, `certReq`).
    - Misuse controls re-framed honestly (built-in limits, anchored audit, remaining risk).
    - Complete list of outbound connections.
    - Two-person rule; capture-loss method; 6.8 mapping corrected; attribution limits in Annex B.
    - TOTP replay protection; re-pin flow; SSE channel bridge on apps.
    - Device-key revocation from the last known-good anchor.
    - GDPR wording on digests.
    - Docker monitor-only.
    - Ear clock exclusion threshold.
    - Owners by role.
    - Estimate: U3 16 wk, E4 6 wk, total ~29 months.
- **Rev 7:** review 5, blockers only (7). Verdict was "not ready for P0"; all seven are addressed:
  - per-record lower time bound from `BEACON` records inside the chains; payload pre-computation stated
  - anchors prove existence, not genuineness; 5-min tamper window and **30-min fork-detection window** (Rekor kept at 30 min) stated in reports and Annex B
  - Meshtastic `lora.tx_enabled=false` with read-back; MeshCore no-TX or disconnect
  - crypto-shredding fixed with a per-case KEK in a never-backed-up keystore, re-encrypted at disposal; cards wrap only KEK-wrapped blobs; remaining risk stated; no-TPM Pi handled (passphrase or Tang/Clevis)
  - TSA accuracy from token or admin-pinned policy table; P0 TSA survey; two named TSAs before E4
  - dongle ownership via btusb unbind/rebind in a `bluewatch-hci` helper with `CAP_NET_ADMIN` only; fallback `AutoEnable=false`
  - signing surfaces named (desktop, CLI on Pi/Linux; mobile does not sign); **pre-authorised resume policy** for unattended sites
  - STREAM construction decided in P0 (aead 0.6 removed `aead::stream`)
  - Estimate ~30 months.
- **Rev 8:** review 6, blockers only (8). Maintainer decisions D5–D7. Changes:
  - fork-detection claim dropped (D5); Rekor is an unlinkable existence anchor
  - lower bound restated as "appended no earlier than"; `observed_before_beacon` flag; ears carry beacons in their own signed chains; drand outage > 10 min → SUSPENDED
  - dongle takeover corrected to kernel behaviour: `AutoEnable=false`, bind in the auto-off window, mgmt verification; no driver unbind/rebind, no sysfs writes
  - TPM 2.0 required for evidence mode (D6): at-rest key sealed in the TPM, keystore key in a TPM NV index (erasable, not wear-levelled); Tang/Clevis and passphrase unlock removed
  - 2-of-n KEK escrow on cards (D7) for recovery; disposal ceremony rotates card decryption subkeys, with disposal "pending" until every holder has rotated
  - automatic reboot resume only with a verified boot chain (Pi secure boot + IMA, or UEFI Secure Boot + measured boot); resume checks that chain heads extend the last anchored heads
  - Meshtastic/MeshCore: remote admin disabled, no-TX read back every 60 s
  - TSA accuracy: token field, or 1 s only under ETSI EN 319 421 policy OID `0.4.0.2023.1.1`
  - Estimate ~31 months.
- **Rev 9:** review 7, blockers only (8). Maintainer decisions D8–D10. Changes:
  - no automatic reboot resume on any host (D8); at-rest key = TPM half + card half; the Pi secure-boot/IMA sealing design removed
  - running build attested by a TPM quote over the IMA log, checked by `verify`; never self-reported
  - TPM platform hierarchy disabled at every boot; owner/lockout auth set; NV index with policy read/delete; no claim about physical erasure inside the chip
  - escrow shares in a separate backed-up escrow file; n ≥ 3 enforced; disposal complete after n − 1 rotations, hard deadline then backup prune; attestable cards only (D9)
  - Ethernet or cellular uplink only, declared as an emitter (D10); mesh nodes over serial with Bluetooth and Wi-Fi off; set → reboot → read back at ARMING
  - dongle takeover corrected (bind in `HCI_AUTO_OFF`, power-off + rebind on `EBUSY`); monitor and ear adapters powered by address because `AutoEnable` is global
  - ears verify drand BLS themselves; ears without a beacon for > 10 min are excluded
- **Rev 10:** review 8, blockers only (6 plan fixes, 2 P0 additions). Paper review closed; P0 starts. Changes:
  - TPM keystore index owner-created and deleted with owner auth (policy-delete indices need the platform hierarchy); x86 firmware-held platformAuth accepted; Pi `TPM2_Clear` by alternate boot stated as a denial of service with escrow recovery
  - build quote verification defined (EK cert, AK activation, nonce, x86 PCR 0–9); labels firmware-rooted / kernel-reported (Pi) / self-reported (ears)
  - at-rest key provider (ADR-024): keyfile for monitor mode and v3.0, TPM + card on evidence hosts with `PRAGMA rekey` at enrolment
  - unlocked at-rest key in the `bluewatch` kernel keyring, so daemon crashes can resume automatically
  - misuse audit scoped: hash-chained only until evidence mode anchors it
  - monitor adapter powered off while ON; ear adapters BR/EDR off; HIL checks BR/EDR
  - P0 additions: Rekor witness cosignatures, second attestable card family, x86 TPM host, EK certificates on SPI modules; disposal ceremony re-wraps the at-rest card half
  - Estimate ~31 months (P0 6 → 7 wk)
- **Rev 10.1 (this, final paper revision):** review 9 found 4 blockers, all plan fixes, no estimate change:
  - quote freshness: qualifyingData hashes the record with the quote field as a placeholder (no fixed point)
  - user-channel dongles controlled over HCI (`HCI_Read_Scan_Enable == 0x00`), not through mgmt; other ear adapters powered off
  - key kept in the persistent keyring with `KeyringMode=shared`, kernel ≥ 5.3, P0 restart test
  - "seal" for anchoring means session seal only; hard Rekor rate limiter
