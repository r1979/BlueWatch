# BlueWatch → Rust: port plan

Status: proposal, revision 5.1. Three independent reviews are folded in (Appendix A). Scope decisions D1–D3 are taken and D4 is open (§0.2).
Baseline: BlueWatch 2.1.0 (`dfb225d`), Python.

---

## 0. Summary

- Port the whole product to Rust: daemon, radios, storage, API, ear agent.
- One UI codebase, **Leptos (wasm)**. The Rust server serves it as the web app, and **Tauri v2** wraps it for desktop (v3.0) and mobile (v3.1).
- **Evidence mode** supports ISO/IEC 27037 procedures: a master switch, cases, raw capture, integrity chains anchored externally, chain of custody, and Annex B export. It ships in v3.2. Every hook it needs (raw frames, audit, UTC time, config digest, roles) is built into v3.0, so nothing is retrofitted.
- **Zero tech debt by construction:** one way to do each thing, decisions in ADRs, no legacy paths, lean blocking gates.
- **Misuse resistance:** a misuse model (stalking) and operator safety are designed in (§10).
- Python 2.1 is **not patched**. Its known issues are listed (§11) and must not be reproduced.

### 0.1 Releases and estimate
| Release | Content | Estimate (1 dev, 30 % contingency) |
|---|---|---|
| **v3.0** | Rust backend, `/api/v1` + SSE, Leptos web UI, Tauri desktop, auth (roles, TOTP, hardware keys), misuse controls, import from 2.1 | ~15 months |
| **v3.1** | Tauri mobile (remote mode only) | ~1.5 months |
| **v3.2** | Evidence mode, anchoring (TSA + public log), validation dossier | ~9 months |
| **Total** | | **~26 months** (~31 months at 60 % contingency; with bus factor 1, treat 30 % as the optimistic case) |

### 0.2 Scope decisions (decided by the maintainer; each recorded as an ADR)
| # | Decision | Effect |
|---|---|---|
| D1 | **Mobile (v3.1) is kept** | as planned |
| D2 | **Anchoring = RFC 3161 TSA + public transparency log** (Sigstore Rekor). No self-hosted witness (§8.7) | saves ~4 wk and all witness operations; only digests reach the public log |
| D3 | **Evidence mode is not gated** on a second maintainer or an external authority. The project has the mandate to build it | v3.2 is planned unconditionally |
| D4 | **Nightly tooling depth** (loom, mutation testing, iai, ZAP) | open; kept until decided |

---

## 1. Current system (2.1.0)

Sizes are approximate (`wc -l`).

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
| Web | `webapp/server.py` (aiohttp, **145 routes**), `templates.py` (630 KB inline HTML/CSS/JS) + 6 page templates | server-rendered strings, JS polling |
| Ear agent | `ear_agent.py` | remote Linux BLE listener |
| Tests | `tests/` (43 files) | pytest, mostly logic |

---

## 2. Principles (binding)

1. **One way to do each thing.** No compat aliases, no legacy UI, no polling next to SSE, no "X or Y" in code.
2. **Every architectural choice is an ADR** in `docs/adr/`. Changing a choice means writing a new ADR.
3. **Dependency direction is enforced in CI:** `model ← decode ← {store, radio-*, hci} ← core ← server`. The UI depends only on `model`, `client` and `ui-core`.
4. **Errors:** `thiserror` per library crate, `anyhow` only in binaries. No `unwrap`/`expect`/`panic` outside tests. No error is swallowed silently.
5. **Time:** newtype `UtcMs` everywhere. Local time exists only in the UI.
6. **Schema:** clean v1 + forward-only numbered migrations. Each migration is tested from empty and from the previous release.
7. **Config:** one typed struct, validated once at startup, with a digest. The DB holds only user preferences and domain data.
8. **Feature flags:** at most two, `meshtastic` (GPL-3 boundary) and `forensic`. All combinations are tested. Fakes instead of flags.
9. **Unsafe:** `forbid` across the workspace, except `bw-hci` (audited, `// SAFETY:` on every block).
10. **No orphan TODOs:** every `TODO`/`FIXME` carries an issue number. No `#[allow]` without a reason.
11. **Temporary code has an expiry date:** `bluewatch-import` ships in every release through **v3.2** and is removed in v3.3, so a user who skips releases can always import 2.1 while Python 2.1 is still installable (§13).
12. **Budgets** (size, memory, latency, coverage) can only be loosened by an ADR.
13. **Owners:** every doc, template and budget has a named owner and a review date (§13).

---

## 3. Architecture

```
crates/
  bw-model      DTOs + domain types (serde, no I/O)
  bw-decode     classifier, AD/sensor/fastpair/LoRaWAN/mesh decoders, RPA/IRK; data tables embedded + versioned
  bw-store      SQLite (SQLCipher build) via rusqlite + refinery; one writer thread + read pool
  bw-hci        HCI user channel: passive LE scan + H4 capture (only crate with `unsafe`)
  bw-radio-ble  BlueZ via bluer (D-Bus): discovery, GATT probe, adapter power control
  bw-radio-wifi nl80211 via neli; RX-only monitor capture (radiotap)
  bw-radio-sdr  rtl_433 / rtl_power / hackrf supervisors
  bw-mesh       Meshtastic protobuf (feature `meshtastic`, GPL-3) + MeshCore codec
  bw-net        mDNS, WiGLE, ntfy, site federation, ear protocol
  bw-core       sensor supervisor, event bus, alerts, crowd, perimeter, rollups, misuse limits
  bw-auth       users, roles, argon2id, TOTP, FIDO2 hardware keys, WebAuthn (conditional), sessions, tokens
  bw-evidence   (feature `forensic`) cases, raw log, sealing, anchoring, custody, audit, bundles
  bw-server     axum: /api/v1 + SSE, static UI, TLS, metrics
  bw-client     typed API client (reqwest native / fetch wasm)
  bw-ui-core    view-models
  bw-ui         Leptos CSR app
  bw-app        Tauri v2 shell
bins/
  bluewatch          daemon + server
  bluewatch-ear      remote ear agent
  bluewatch-import   2.1 → v1 importer (removed in v3.3)
```

### Crate decisions (each has an ADR)
| Need | Choice | ADR |
|---|---|---|
| BLE | §4 (bluer + bw-hci, dedicated evidence dongle) | 001 |
| Async runtime | tokio | 002 |
| HTTP | axum + tower-http / reqwest (rustls) | 003 |
| SQLite | rusqlite with **`bundled-sqlcipher`** for every DB (the monitor DB is keyed with the at-rest key; `bundled` and `bundled-sqlcipher` cannot coexist in one binary) + refinery; one writer thread; r2d2 read pool; WAL; `temp_store=MEMORY` | 004 |
| Wi-Fi | neli (nl80211) + pcap-file | 005 |
| Crypto primitives | RustCrypto: sha2, hkdf, ed25519-dalek, p256 (FIDO keys), aes/ctr (RPA, lorasniff), chacha20poly1305; age for bundles | 006 |
| Time | jiff | 007 |
| OpenAPI | utoipa | 008 |
| UI | Leptos CSR; MapLibre + uPlot loaded per route | 009 |
| App shell | Tauri v2 + keyring + updater plugins | 010 |
| **Encryption at rest** | key hierarchy, §8.9 | 011 |
| **Update security** | §13 | 012 |
| mDNS / TLS / metrics / logs / CLI | mdns-sd / rustls + rcgen / metrics + prometheus exporter / tracing / clap | — |

### Runtime design
- **Sensor trait:** every radio yields `RawFrame { sensor_id, ts_utc: UtcMs, ts_mono, boot_id, bytes, meta }`. Decoding happens after that. Fakes implement the trait for tests and demo mode.
- **Event bus:** RawFrame → decode → `Event` → bounded `broadcast` → writer, alerts, SSE. Backpressure shows in metrics, and drops are counted, never silent.
- **Supervisor:** a task tree with restart backoff and health per sensor, plus systemd `sd_notify` watchdog.
- **Data tiers:** raw sightings → minute → hour rollups, retention per tier (§9). Daily CSV export kept.
- **SD-card wear:** batched transactions and checkpoint tuning.

---

## 4. BLE architecture (ADR-001)

Facts:
- BlueZ D-Bus discovery always scans **actively** (scan requests). The 2.1 scanner relies on it.
- A host adapter sees only **HCI LE Advertising Reports** (filtered and deduplicated by the controller), not link-layer traffic.
- Passive scanning needs `LE Set Scan Parameters (passive)` over the **HCI user channel**. Binding the user channel requires the adapter to be **down** and gives one process **exclusive** use. While it is bound, the kernel's mgmt interface (and so bluetoothd) loses the controller; on close, the kernel re-registers it and bluetoothd may re-initialise it.

Decision: **evidence capture needs a dedicated USB dongle.** The single-adapter fallback is dropped. Flipping one adapter would power-cycle the controller, leave a capture gap, and risk the Pi 3's UART-attached BCM43438 not coming back.

| Role | Adapter | Stack |
|---|---|---|
| **Monitor** | built-in or any | bluetoothd + `bw-radio-ble` (bluer): discovery, GATT probe, BLE mesh, power-cycle recovery via D-Bus `Powered` |
| **Evidence** | dedicated USB dongle from the supported list, **never managed by bluetoothd** | `bw-hci` holds the user channel for the whole time evidence mode is ON |

- **Keeping bluetoothd away from the dongle:** a udev rule plus a bluetoothd configuration, with the exact mechanism fixed by the P0 spike. ARMING verifies that bluetoothd does not manage the adapter.
- **Capture:** pcapng `LINKTYPE_BLUETOOTH_HCI_H4_WITH_PHDR` (201). The 4-byte direction header is in network byte order: 0 = host→controller (sent), 1 = controller→host (received).
- **Known limits, documented:** no SCAN_RSP in passive mode, so fewer names. "Raw" means HCI events as delivered by the controller. A link-layer sniffer (nRF Sniffer, `LINKTYPE_BLUETOOTH_LE_LL_WITH_PHDR`) may be added later as a separate sensor.
- **P0 spike, an exit gate** (Pi 3 and Pi 4, at least two dongle models):
  - passive scanning works while the monitor adapter keeps working
  - a second sniffer sees **zero scan requests** from the dongle
  - the dongle is re-acquired cleanly after a daemon crash (kill -9) and after a USB re-plug
  - bluetoothd never grabs it

---

## 5. Storage and migration

- **Clean v1 schema:** UTC ms, foreign keys, indexes designed from the queries.
- **Databases (all SQLCipher builds, ADR-004):**
  - monitor DB `bluewatch.db`, keyed with the instance at-rest key (§8.9)
  - per-case evidence stores (v3.2), keyed per case
- **`bluewatch-import`:**
  - Streams and resumes, shows progress, can run on another machine.
  - Converts local times to UTC with the recorded or configured timezone.
  - Never writes to the source DB.
  - Tested on real 2.1 DBs, including a ≥ 10 GB one.
- **Passwords are not imported** (SHA-256 hashes). The first login sets a new password, using a one-time code printed by the importer.
- **Parity:** fixtures captured from Python. Rust must produce **semantically equal, normalised** results (UTC, v1 shapes, §11 exclusions).
- **Fixture exporter supply chain:**
  - Runs Python 2.1 with dependencies pinned via `pip --require-hashes`, in a network-less container.
  - Outputs are committed once and reviewed. The exporter is never part of the build.

---

## 6. Server, API, security

- **API surface:** only `/api/v1/*` plus one SSE stream, `/api/v1/stream`, with typed events. OpenAPI generated from code. Breaking changes need `/api/v2`, never aliases.
- **Static UI:** embedded assets, strict CSP (`default-src 'self'`, no inline script). WCAG 2.2 AA target (§7).
- **Auth (`bw-auth`):**
  - Passwords: argon2id.
  - Login rate limit: per IP and per account, with backoff.
  - Sessions: in the DB, rotated on login, purged on schedule; "log out everywhere".
  - Second factor, by role:

    | Role | Second factor |
    |---|---|
    | viewer, operator | TOTP |
    | admin | TOTP or a hardware key |
    | `defr` (v3.2) | **hardware key required** (FIDO2, P-256) |

  - Hardware keys work through the **native side**: CTAP2 over USB in the desktop app and CLI, or WebAuthn in browsers when the server has a real hostname and a trusted certificate. WebAuthn can't use an IP as the RP ID, and webview support is patchy.
- **Clients:**
  - Web: `SameSite=Strict; HttpOnly; Secure` cookies.
  - App/API: scoped, revocable bearer tokens.
- **TLS:**
  - HTTPS by default, self-signed (rcgen) or ACME/own certificate.
  - **Apps never use webview fetch for the API.** All API calls go through the native `bw-client` (Tauri commands), which pins the server certificate on first use: fingerprint shown, user confirms. This is needed on iOS, where WKWebView rejects self-signed certificates.
  - `/metrics` binds to 127.0.0.1 unless configured otherwise, with a token.
- **Secrets at rest:** wrapped by the instance at-rest key (§8.9). The API never returns secrets.
- **Ear protocol (Linux `bluewatch-ear`):**
  - TLS with a pinned server certificate.
  - Ed25519 ear key, enrolled with a one-time code and fingerprint confirmation, revocable.
  - Frames are signed and carry seq + nonce. Ears report clock source and offset (§8.6).
- **ESP32 (third-party firmware):** monitor-only. It is excluded from evidence mode because it cannot sign frames.

---

## 7. UI: Leptos everywhere, Tauri for apps

| | Web | Desktop (v3.0) | Mobile (v3.1) |
|---|---|---|---|
| Shell | browser | Tauri v2 | Tauri v2 |
| UI code | `bw-ui` | same build | same build |
| API calls | browser fetch | native `bw-client` | native `bw-client` |
| Mode | — | remote, or **local sensor** (starts the `bluewatch` daemon as a sidecar on loopback) | remote only; **no sidecar configuration in mobile bundles** |
| Native | — | tray, notifications, file save, deep links, signed auto-update, FIDO2 | notifications |

- **Pages:** Dashboard, Device Details, Radar, Drone warning, RF, Mesh, Crowd, Ears, Settings (drag-and-drop categories). Evidence pages are added in v3.2.
- **Shared screen logic:** lives in `bw-ui-core`, unit-tested. Components stay thin.
- **Budgets:**
  - Measured in P0 with a realistic set of pages, then fixed **per route** and enforced in CI.
  - Starting target: ≤ 500 KB brotli wasm for the initial route.
  - JS libraries (MapLibre, uPlot) are budgeted separately and loaded only on their routes.
  - If the target can't be met, an ADR sets the measured number. Code splitting is not assumed.
  - Dashboard interactive in ≤ 3 s at a 4× CPU throttle.
- **Accessibility:** **WCAG 2.2 AA**. Keyboard navigation, ARIA, table fallbacks for the radar and day rings, colour-blind safe palette. axe checks in E2E.
- **i18n:** Fluent; English at first; the maintainer owns the string catalogue.
- **Cutover:** Python stays the product until every page has reached parity. No legacy UI in Rust.

---

## 8. Evidence mode — ISO/IEC 27037 support (v3.2)

Sources: ISO/IEC 27037:2012 (cl. 5–7, Annex B), `biblio/ISO27037_DigitalEvidenceforDEFR.pdf`, Luthfi et al., JOIV 10(4) 2026. Tool validation follows ISO/IEC 27041; replay and analysis follow 27042.

### 8.1 Scope, claims, threat model
- 27037 guides **people and procedures**, and software cannot be certified against it. BlueWatch publishes a **support matrix** (§8.11): **enforced**, **recorded**, or **procedural**. Never "compliant".
- BlueWatch is a **live acquisition tool for wireless sources** (cl. 7.2). The source is volatile, so reliability rests on a validated tool, raw data, integrity proof and documentation.
- **Threat model:**
  - **Integrity:** provable only up to the last external anchor. An attacker with root on the device can alter anything not yet anchored. Every report states the maximum unanchored window.
  - **Time:** device timestamps are **claims**. The trusted bounds are the transparency log's signed integration time and the TSA `genTime`. Reports state both bounds per segment: the log window (≤ 5 min) and the TSA interval (≤ 15 min).
  - **Device seizure, operator coercion:** see §10.
  - **Procedural, outside the tool:** physical security, competence, legal authority.

### 8.2 Master switch
States: `OFF` → `ARMING` → `ON` → `DISARMING` → `OFF`, plus `SUSPENDED`.

| | OFF | ON |
|---|---|---|
| BLE | monitor adapter only | monitor adapter unchanged + **evidence dongle** captures passively |
| Other radios | normal | Wi-Fi RX-only monitor interface; SDR receive only; mesh TX, ask and discover disabled; ESP32 excluded |
| Monitor DB | normal | receives **no** records from evidence sensors (case data goes only to the case store) |
| Capture | decoded only | raw log + chains + anchoring |
| UI | normal | banner listing evidence sensors, muted and excluded ones |

**ARMING** (by `defr` with hardware key, plus a reason):
1. An **open case with a legal basis** (§8.3).
2. **Preflight:**
   - evidence dongle present and not managed by bluetoothd
   - swap disabled or encrypted
   - core dumps disabled
   - enough disk space
3. **`selfcheck`:**
   - the daemon build hash appears in a published validation report
   - test vectors pass
   - data tables pinned and hashed
4. **Clock check** (§8.6).
5. **Anchoring reachable** (§8.7).
6. Sensors reconfigured; Linux ears acknowledge, otherwise they are excluded and listed.
7. A signed `MODE_ON` record: case, who, when, where, reason, preflight, selfcheck, clock, inventory, config digest. Then an automatic **Snapshot now** (6.8).

If any step fails, the switch stays `OFF`. There is no forced ON.

**DISARMING** (`defr` + hardware key + reason): seal, anchor the final heads, write `MODE_OFF`, verify the chains, restore.

**Goes to `SUSPENDED`** (no capture, held data intact, banner shown):
- after a reboot or crash, if the re-run of steps 2–5 fails (on success: resume and write a `GAP` record)
- **anchoring unavailable** beyond the maximum unanchored window
- **integrity disagreement** (§8.7)
- clock trust lost (§8.6)

Leaving `SUSPENDED` needs a `defr` action that writes a signed record with the cause and the resolution.

**Other rules:**
- Settings that would weaken evidence mode are refused while ON. An override is a `CHANGE` record with a justification and needs the hardware key.
- Interfaces: `/api/v1/forensic`, SSE `forensic_state`, CLI `bluewatch forensic`, tray item, metric gauge.

### 8.3 Cases
- **Fields:** UUID, title, authority (name, address), legal basis, purpose, jurisdiction profile, DEFR/DES, **expiry**, minimisation filters (zones, device classes, time window), briefing notes.
- **One capturing case per instance (v3.2 restriction, documented):**
  - Overlapping investigations at one site need separate instances and dongles, or must wait.
  - Commingling cases in one store is not allowed.
  - Routing frames to several cases by filter is a possible later ADR.
- **Multi-site cases:** each site runs its own session (own switch, chains, anchors). The case lists its site sessions, and the bundle carries each site's roots separately. There is no merged cross-site root, and reports say so.

### 8.4 Capture formats (raw log, per sensor)
| Source | Format |
|---|---|
| BLE (evidence dongle) | pcapng `LINKTYPE_BLUETOOTH_HCI_H4_WITH_PHDR` (201), direction header as in §4 |
| Wi-Fi | pcapng radiotap (127), RX-only monitor interface |
| rtl_433 | JSONL `bw-raw/rtl433 v1` |
| Mesh / LoRa | JSONL `bw-raw/mesh v1` (radio params, base64 frame, decoder version) |
| Linux ears | the ear's signed frames, wrapped with signature + seq |

Specs live in `docs/formats/`. pcapng sources open in Wireshark and tshark.

### 8.5 Integrity
- **Record:** `h_i = SHA-256("bw.rec.v1" ‖ CBOR_canonical{prev, seq, ts_utc, ts_mono, boot_id, sensor_id, payload})`. One chain per sensor; the head is written in the same transaction.
- **Segment** (per sensor, 5 min or 64 MB): a Merkle tree over the record hashes. The manifest holds root, first and last head, file SHA-256 and count, and is signed with the device key.
- **Session root:** a Merkle tree over all segment-manifest hashes, recomputed at each seal.
- **Hashing:** SHA-256 only; canonical CBOR with domain tags.
- **Floats:** none in hashed or replayed data. Decoded values are fixed-point integers with explicit units.

### 8.6 Clock
- **Sources:**
  - chrony with **NTS** servers, or
  - GPS + PPS checked against NTS, agreeing within **50 ms**, otherwise treated as spoofed or faulty. GPS alone is refused.
- **Thresholds:** |offset| ≤ 100 ms to arm. Records go `clock_untrusted` beyond 1 s. More than 5 min untrusted → `SUSPENDED`.
- **Self-reported values:** source, offset and stratum are recorded as **claims**. The trust bounds are the anchors (§8.1).
- **Ears:** must run NTS-synced chrony, otherwise their frames are marked `clock_untrusted`.
- **No RTC on Pi 3:** cannot arm or resume until synced.

### 8.7 External anchoring (D2: TSA + public transparency log)
- **Two independent anchors:**
  - **Public transparency log:** Sigstore **Rekor**, configurable. Entries are `hashedrekord` records: a SHA-256 digest + signature + public key. Rekor returns an inclusion proof, a signed entry timestamp (integration time) and a signed **checkpoint**.
  - **RFC 3161 TSA:** configurable; qualified eIDAS TSAs supported. The policy OID and certificate chain are stored.
- **What is anchored:** the digest `SHA-256("bw.anchor.v1" ‖ CBOR{case_tag, seq, session_root, heads: [(sensor_tag, head)]})`.
  - `case_tag` = HMAC(case key, case_id); `sensor_tag` is built the same way.
  - **Only the digest and signature are public.** The preimage stays in the case store and the bundle.
  - The anchor is signed with a **per-case anchoring key** (Ed25519, created at ARMING, certified by the device key in the case store), so public entries can't be linked across cases or to the device.
- **Cadence:**
  - Rekor every **2 min**, with a heartbeat when idle, giving a constant pattern.
  - TSA every **15 min** and at every seal and `MODE_OFF`.
  - Maximum unanchored window: 5 min.
  - Rates stay well inside public rate limits. The configured log and TSA are an ADR, with a second provider as a fallback.
- **Verification on the device:**
  - every inclusion proof is checked
  - every new checkpoint must be **consistent** with the last stored one (consistency proof), which detects forks and rollback
  - checkpoints are stored in the case store and the bundle
- **Trust bootstrap:**
  - Rekor's public key comes from the **Sigstore TUF trust root**, pinned in the release and updated through TUF.
  - The TSA certificate chain is configured by an admin.
  - A DEFR confirms both fingerprints at enrolment; this is recorded as an `ANCHOR_ENROLLED` custody event signed with the DEFR hardware key.
- **Log or TSA key compromise:** handled by Sigstore trust-root rotation (TUF) or TSA certificate revocation. Anchors stay valid if they are corroborated by the other anchor type before the compromise time. Anchors with no such corroboration are flagged in reports.
- **Outage:**
  - Retry, then the fallback provider.
  - Beyond the maximum unanchored window → `SUSPENDED` (§8.2), with an `ANCHOR_GAP` record.
- **Integrity disagreement:** a failed inclusion or consistency proof, or a local chain head that doesn't extend the last anchored head.
  - The switch goes to `SUSPENDED` and an alarm is raised.
  - Resuming needs a `defr` to write a signed `EPOCH` record. It references the last good anchor, the conflicting data and the reason, and starts epoch N+1 chained from it.
  - Reports list every epoch and alarm.
- **Independence:** both anchors are third parties, independent of the operator. A private log is out of scope; if one is ever needed, it is a new ADR.
- **Legal:**
  - The public log receives only digests of encrypted-at-rest data, signed with unlinkable per-case keys. Public log entries are **permanent**, which the DPIA notes; digests are not personal data on their own.
  - The TSA receives only digests.
  - Both are listed as recipients in the DPIA, with transfer assessments.

### 8.8 Keys
| Key | Type | Origin / storage | Rotation / revocation |
|---|---|---|---|
| Device signing key | Ed25519 | created at evidence enrolment; wrapped by the at-rest key (§8.9) | custody event signed by old + new key + DEFR, anchored; compromise → revocation with time, later segments flagged |
| DEFR key | P-256 on a **FIDO2 hardware key** | enrolled by an admin, fingerprint verified in person or out-of-band, recorded in instance custody | the **DEFR revocation list** sits in the instance custody chain (anchored); a lost key is revoked, and a new key is enrolled |
| Per-case anchoring key | Ed25519 | created at ARMING, certified by the device key; wrapped by the case DEK | lifetime = case |
| Rekor / TSA keys | — | third parties; trust root via Sigstore TUF / configured chain (§8.7) | per §8.7 |
| Case data key (DEK) | 256-bit | random per case | none (lifetime = case); destroyed at disposal |

There is no escrow of signing keys. Losing the device key never invalidates existing evidence, which stays verifiable with the published public key.

### 8.9 Custody, audit, encryption at rest, disposal
- **Custody events:**
  - Kinds: `IDENTIFIED`, `ACQUIRED`, `SEALED`, `ANCHORED`, `VERIFIED`, `CHECKED_OUT`, `CHECKED_IN`, `COPIED`, `EXPORTED`, `TRANSFERRED`, `IMPORTED`, `CHANGE`, `GAP`, `EPOCH`, `SUSPENDED`, `HOLD_RENEWED`, `DISPOSED`, `KEY_ENROLLED`, `KEY_REVOKED`, `ANCHOR_ENROLLED`, `ANCHOR_GAP`.
  - Fields: evidence id, actor, UTC + monotonic time, location, purpose, authority reference, justification.
- **Two custody chains, both hash-chained and anchored like the case chains:**
  - **Case chain:** inside the case store.
  - **Instance chain:** outside any case store. Holds keys, enrolments, revocations, `DISPOSED` tombstones and the audit trail.

  SQLite triggers only guard against accidents. **Integrity comes from the chains and anchors, not the triggers.**
- **Encryption at rest (ADR-011), key hierarchy:**
  - **Instance at-rest key:** sealed by systemd-creds (TPM2 where present) or unlocked by a passphrase at boot. It protects the monitor DB, secrets and the device key. It is never stored unwrapped.
  - **Case DEK:** wrapped by the at-rest key and by a DEFR recovery key (hardware key). From it, HKDF derives:
    - the **SQLCipher raw key** for the case DB (SQLCipher's own AES-256 + HMAC page format)
    - the **segment key** for the raw segment files (XChaCha20-Poly1305 STREAM)

    One DEK feeds two documented constructions, so destroying the DEK destroys both.
- **What is encrypted, stated exactly:** case stores and segment files **at rest**, including WAL and journals. The following controls cover the rest, each checked by preflight or a test:
  - `temp_store=MEMORY`
  - swap disabled or encrypted (preflight)
  - core dumps disabled: `RLIMIT_CORE=0`, `PR_SET_DUMPABLE=0`
  - the monitor DB gets no evidence data (§8.2)
  - evidence API responses send `Cache-Control: no-store`
  - the evidence pages keep nothing in browser storage
  - exports are encrypted bundles; a plaintext export is an explicit, recorded `EXPORTED` event
  - replay output goes to an encrypted working store

  Memory contents, the screen, and what a person copies by hand are out of scope, and the docs say so.
- **Hold:** until **case expiry**; renewal is a `HOLD_RENEWED` event; no indefinite hold.
- **Disposal = crypto-shredding:**
  - Every wrapped copy of the DEK is destroyed, and a `DISPOSED` tombstone goes to the instance chain.
  - Replicas and backups only hold ciphertext, so disposal covers them.
  - Exported bundles (DEK re-wrapped for the recipient) are outside the operator's control after export, which the Annex B report states.

### 8.10 Export, transfer, import, replay
- **Bundle:**
  - raw segments
  - manifests, anchors with inclusion proofs and checkpoints
  - TSA tokens
  - custody and audit extracts
  - session docs
  - public keys and enrolment records
  - pinned data-table hashes
  - **session header with the decoder build hash**
  - validation report reference
  - **Annex B report** (HTML + PDF)
  - encrypted to the recipient (age X25519)
- **IRKs:** included, encrypted for the recipient, with an `EXPORTED` custody event naming the disclosure, so RPA resolution can be replayed. If the IRKs are withheld, the report states that RPA resolution can't be replayed.
- **Annex B content:**
  - authority name and address
  - DEFR authorisation, training and qualification statement
  - purpose
  - actions taken, and who did what and when
  - chain of custody
  - items acquired and excluded, with justifications
  - methods and tools, with build hash and validation report
  - anchoring providers
  - anchoring and time bounds (§8.1)
  - epochs and alarms
  - export scope, including the shredding limits
  - optional expert-witness acknowledgement and court order reference
- **Verify before analysis** (the bridge to 27042): `bluewatch verify` checks hashes, signatures, inclusion proofs, checkpoint consistency and TSA tokens. Analysis and export refuse an unverified case. Receivers record `IMPORTED` + `VERIFIED`.
- **Replay:**
  - `bluewatch replay` rebuilds the decoded view with the pinned decoder build and tables.
  - The digest is taken over a **canonical export** (sorted CBOR, fixed-point values).
  - The replay test runs on **aarch64 and x86_64**, and both must match.

### 8.11 Support matrix
**E** = enforced, **R** = recorded, **P** = procedural.

| Clause | Requirement | BlueWatch | Type | Test |
|---|---|---|---|---|
| 5.1 | prioritisation | case intake fields | R | `case_intake_required` |
| 5.2 | relevance, reliability, sufficiency; validated processes | relevance tags + justification; selfcheck gate; audit | E/R | `arming_requires_selfcheck` |
| 5.3.1 | sufficiency | observed vs in-scope totals, filters | R | `sufficiency_report_snapshot` |
| 5.3.2 | auditability | anchored audit chain; `assessor` role | E | `audit_chain_verifies` |
| 5.3.3 | repeatability | replay, canonical digest, pinned build and tables, cross-architecture | E | `replay_digest_cross_arch` |
| 5.3.4 | reproducibility | open formats with specs | E | `pcapng_tshark_parses` |
| 5.3.5 | justifiability | mandatory justifications | E | `justification_required` |
| 5.4.1 | minimise handling, account for changes | originals read-only; verified copies; `CHANGE`/`EPOCH` | E | `original_never_opened_rw` |
| 5.4.2 | identification, volatility | sensor inventory with serials; volatility class; RPA/merge flags | R | `inventory_snapshot` |
| 5.4.3 | collect vs acquire, exclusions | physical item records; exclusion list | R/P | `exclusion_needs_reason` |
| 5.4.4 | least intrusive, verified copies | passive dongle; hashes at capture; verify | E | `evidence_dongle_no_scan_req` (HIL) |
| 5.4.5 | preservation, confidentiality | chains, anchors, encryption at rest (scope §8.9), holds | E | `tamper_detected`, `case_data_encrypted_at_rest`, `no_evidence_in_monitor_db` |
| 6.1 | chain of custody | case + instance chains | E | `custody_fields_complete` |
| 6.2, 6.9 | site, packaging, transport | checklists | P/R | — |
| 6.3, 6.4 | roles, competence | roles + competence statement + hardware key for DEFR | E/R | `role_matrix` |
| 6.5 | reasonable care | preflight; watchdog seals on low disk or power | E | `fault_power_cut_seals` |
| 6.6 | documentation, clock, identifiers | clock claims + anchor bounds; serials | E/R | `clock_gate` |
| 6.7 | briefing | notes in case | R/P | — |
| 6.8 | volatility first | automatic Snapshot now | E | `snapshot_first_segment` |
| 7.2 | no pairing-changing devices; live acquisition | radio guard | E | `radio_guard_blocks_tx` |
| Annex B | transfer docs | generated per bundle | E | `annex_b_snapshot` |
| 27041 | tool validation | release validation report | R/P | release checklist |
| 27042 bridge | verify before analysis | verify gate | E | `analysis_requires_verify` |

### 8.12 Validation dossier (`docs/iso27037/`)
- A **validation report per release and per supported hardware set** (Pi 3/4/5 + listed dongles), bound to the **reproducible daemon binary hash**. Reproducibility is claimed for the daemon only, not for wasm or Tauri bundles, and is proven by the P0 spike.
- It covers known-input tests, error rates, and known limits: controller filtering, no SCAN_RSP, channel-hopping misses, Apple random MACs, the one-case restriction, and no cross-site root.
- Also: SOP template, Annex A checklist, DPIA (§9), threat model (§8.1, §10), format specs.
- **The legal templates** (SOP, DPIA, privacy notice, legal-basis tree) **get external legal review** before v3.2. They have a named owner and a review date.

---

## 9. Privacy and GDPR

- **The operator is the controller.** Continuous passive capture of third parties' identifiers by a private person often has **no valid legal basis**:
  - The household exemption fails once data is federated or shared.
  - Some EU states treat passive radio capture under telecom secrecy rules (ePrivacy Art. 5).
- **First-run wizard:**
  - Walks through a **legal-basis decision tree** (docs).
  - Records purpose, basis and jurisdiction.
  - Requires the operator to acknowledge that legal review is needed before federation or evidence mode.
- **Privacy-preserving defaults:**
  - Minimisation on (zones, device classes).
  - **Federation off.**
  - Raw sightings 30 days, minute rollups 90 days, hour rollups 1 year; unknown devices with no activity removed after 90 days.
- **Pseudonymisation:** exports and federation use keyed hashes (HMAC, salt rotated monthly). The docs call this pseudonymisation, not anonymisation.
- **Data subject requests:** most subjects can't be identified by the operator. **Art. 11** applies, and the docs explain how a data subject can supply identifiers (e.g. their own MAC/IRK) so a request can be handled. Monitor data can be searched, exported and deleted by MAC or identity. Case data is kept under **Art. 17(3)(e)** with the documented claim recorded in the case.
- **Recipients:** the transparency log and TSA (§8.7, digests only) and ntfy/WiGLE when used are listed in the DPIA, with transfer assessments.

---

## 10. Misuse and operator safety

**Misuse (stalking) model.** The capabilities that enable following one person are device watchlists, arrive/leave alerts, identity merges, RPA resolution with IRKs, and the 24-hour replay. Controls:
- **Watch and alert features:**
  - Every watch has a **reason**, is in the audit trail, and has an **expiry** (default 30 days, renewable).
  - At most 25 active watches per instance, by default.
  - Watched devices show the watcher in the audit view to every admin.
- **IRK import:**
  - A warning, plus a declaration that the device belongs to the operator or that its owner consented.
  - Audited.
  - The IRK is encrypted at rest and never returned by the API.
- **Identity merges and RPA resolutions:** audited, with an export of "who followed what" for accountability.
- **Federation:** watches and IRKs **never** leave the instance.
- **No telemetry and no phone-home.** Update checks are the only outbound call, and they can be disabled.

**Operator safety:**
- **Seizure:** keys are never on disk unwrapped. **`bluewatch lock`** (also from the desktop tray) drops the at-rest key and DEKs from memory and stops capture. Unlocking needs the boot passphrase or TPM plus an admin.
- **Case data revealing sources:** briefing notes and authority fields are case data, encrypted with the case DEK. A "minimal attribution" guide in the docs covers what to put in cases and in Annex B.
- **Coercion:** documented as out of scope for software. No hidden volumes or duress codes, since those would weaken the evidential claim.

---

## 11. Known issues in Python 2.1 — not to be reproduced

Python is not patched. Parity tests exclude these explicitly.

| # | Issue (2.1) | Where | Rust design |
|---|---|---|---|
| S1 | password = salted single SHA-256 | `webapp/server.py:131,232` | argon2id; reset at import |
| S2 | no login rate limit | `server.py` login | §6 |
| S3 | in-memory sessions, never purged | `server.py:264,435` | §6 |
| S4 | over-the-air strings via `innerHTML` (~98 uses vs ~83 escapes) | `webapp/templates.py` | Leptos auto-escaping; strict CSP |
| S5 | no CSRF protection / cookie flags found | `server.py` | SameSite=Strict + bearer split |
| S6 | secrets and IRKs in plaintext | `db.py` | at-rest key (§8.9) |
| S7 | UI + metrics on 0.0.0.0 over HTTP; metrics without auth | `daemon.py:131`, `prometheus.py:93` | §6 |
| C1 | naive local `datetime.now()` | many | `UtcMs`; DST tests |
| C2 | unsupervised `create_task` | `daemon.py` | supervisor |
| C3 | broad `except Exception` | several | principle 4 |
| C4 | ad-hoc migrations | `db.py:700–734` | refinery |
| C5 | SQL with interpolated identifiers | `db.py` | static SQL |
| C6 | connection per call, many writers | `db.py` | single writer |
| C7 | active scanning only; GATT to strangers | `scanner.py`, `active_scan.py` | §4; GATT probe opt-in |
| M1 | watchlists and alerts with no audit, expiry or limit | watch features | §10 |

---

## 12. Quality gates

### 12.1 PR gate — blocking, ≤ 15 min
- `cargo fmt --check`, `taplo`, `leptosfmt --check`, `typos`
- `clippy -D warnings` with a curated deny list: `unwrap_used`, `expect_used`, `panic`, `todo`, `dbg_macro`, `print_stdout`, `indexing_slicing` + `arithmetic_side_effects` (decoders), `let_underscore_must_use`, `cast_possible_truncation`, `float_arithmetic` (in `bw-evidence` and the replay path)
- rustc: `unsafe_code = forbid` (except `bw-hci`), `missing_docs` on `bw-model`/`bw-client`, `unused_crate_dependencies`
- `cargo-deny` + dependency-direction check
- `cargo nextest` (unit, bounded property, integration) + doctests
- Fuzz smoke: 30 s per decoder target the PR touches
- `wasm-bindgen-test`; Playwright Chromium smoke (login, dashboard, device details, SSE)
- Coverage may not drop; floor 80 % on `bw-decode`, `bw-store`, `bw-ui-core` (+ `bw-evidence`)
- Per-route size budgets, OpenAPI breaking-change diff, migration tests

### 12.2 Nightly — non-blocking, triaged within 48 h
- **Fuzzing:** long runs of all targets.
- **Browsers:** Playwright on Chromium + Firefox with the full flows, plus axe (WCAG 2.2 AA).
- **Build matrix:** `cargo-hack` powerset (4 combinations); cross builds; Tauri desktop bundles.
- **Supply chain:** `cargo-audit`, trivy.
- **Server:** schemathesis.
- **Fault injection:** disk full, kill -9, clock jump, SQLite busy, ear disconnect, anchoring offline, dongle unplug.
- **Replay:** cross-architecture replay digest.
- **Subject to D4:** loom models, iai-callgrind, ZAP baseline.

### 12.3 Weekly / monthly
- **Weekly HIL** (self-hosted Pi 3 + Pi 4, dongles, RTL-SDR, LoRa board):
  - zero scan requests from the evidence dongle
  - dongle re-acquired after a crash or re-plug
  - monitor adapter unaffected
- **Monthly:** `cargo-mutants` report (subject to D4).

### 12.4 Pre-release, blocking
- HIL, a 72 h Pi 3 soak, install/upgrade, import of a real 2.1 DB
- Reproducible daemon build check, SBOM, signed artifacts and TUF metadata (§13)
- Validation report (v3.2)

### 12.5 Test layout
| Level | Tools | Location |
|---|---|---|
| Unit | nextest, rstest, insta | in-module |
| Property | proptest, proptest-state-machine | `tests/prop_*` |
| Fuzz | cargo-fuzz | `fuzz/` |
| Golden / parity | insta + sandboxed fixture exporter | `tests/golden/` |
| Integration | real SQLCipher, pty serial, fake sensors | `crates/*/tests/` |
| Service / API | `tower::ServiceExt`, schemathesis | `crates/bw-server/tests/` |
| Replay | canonical digest, two architectures | `tests/replay/` |
| E2E web | Playwright + axe | `e2e/web/` |
| E2E desktop | `tauri-driver` | `e2e/app/` (nightly) |
| HIL | self-hosted runner | `hil/` |

- **Deferred to v3.1:** WebKit Playwright, visual regression, mobile E2E.
- **Bug fixes:** every fix includes a test that failed before it.
- **Support matrix:** every §8.11 row names a test, and a script checks that the named test exists.
- **Local = CI:** `just pr`, `just nightly`, `just hil`; pinned toolchain; sccache.

---

## 13. Release, updates, rollout, rollback, operations

- **Versioning:** semver; `stable` and `beta` channels.
- **Update security (ADR-012):**
  - **TUF metadata** (`tough` crate) for daemon, ear and `.deb` updates, with separate root, targets, snapshot and timestamp keys.
  - Root keys are offline, on hardware tokens, with **two holders**. Rotation and revocation follow TUF.
  - **Signed apt repository** for `.deb`.
  - **Tauri updater key:** its own key, rotated through a TUF-signed key announcement. The rotation procedure is documented.
  - **Ears:** auto-update is opt-in, through the same TUF channel, and verified before swap with rollback on failed start.
  - The update check is the only outbound call (§10), and it can be disabled.
- **Artifacts:**
  - static binaries (aarch64, armv7, x86_64)
  - `.deb`
  - Docker image (distroless; bluez on the host; the evidence dongle passed through with `CAP_NET_ADMIN`)
  - Tauri desktop bundles
- **Rollout:**
  1. Beta.
  2. 2-week shadow run (Rust on a copy of the imported DB next to Python).
  3. Stable.
- **Rollback:**
  - The import is non-destructive, so Python 2.1 can run again on the original DB.
  - Data captured since cutover is lost to Python; this is documented.
  - Python 2.1 stays installable (not maintained) until v3.3, which is also when the importer is removed (§2.11).
- **Backup and restore:**
  - Monitor DB: SQLCipher online backup.
  - Evidence stores: ciphertext replication (restic append-only).
  - Restore is followed by `bluewatch verify`.
- **Docs (mdBook):**
  - user guide
  - operator SOP
  - API
  - ADRs
  - formats
  - threat and misuse models
  - DPIA and legal-basis tree
  - minimal-attribution guide
- **Ownership:**
  - The maintainer owns all docs and budgets, each with a review date (every release).
  - The legal templates are reviewed externally before v3.2.
  - Bus factor 1, mitigated by ADRs, docs written first, `just` reproducibility and a documented HIL rig.

---

## 14. Phases and estimate (one developer, serial)

| Phase | Content | Weeks |
|---|---|---|
| **v3.0** | | |
| P0 | workspace, PR gate, ADRs 001–012, sandboxed fixture exporter; **spikes**: evidence dongle on Pi 3/4 (incl. crash re-acquire), Pi 3 budget, per-route wasm budget, reproducible daemon build | 4 |
| P1 | `bw-model`, `bw-decode`, fuzz targets | 4 |
| P2 | `bw-store` (SQLCipher), v1 schema, `bluewatch-import` | 4 |
| P3 | sensors, `bw-core`, `bluewatch-ear`; Pi 3 soak exit gate | 8 |
| P4 | `bw-auth` (TOTP, FIDO2), `bw-server`, misuse controls (§10) | 6 |
| U1–U2 | `bw-client`, `bw-ui-core` | 4 |
| U3 | Leptos pages to parity, WCAG 2.2 AA | 10 |
| U4 | Tauri desktop (sidecar, native client, tray, updater, FIDO2) | 3 |
| Q | nightly/HIL infrastructure, E2E | 3 |
| D | docs, TUF/apt/signing, release process | 3 |
| R | beta, shadow run, cutover | 2 |
| | subtotal 51 wk × 1.3 | **≈ 66 wk (~15 mo)** |
| **v3.1** | Tauri mobile (native client, no sidecar), WebKit E2E, visual regression | 5 × 1.3 ≈ **6.5 wk** |
| **v3.2** | | |
| E1 | master switch, preflight, cases, roles, DEFR hardware keys | 3 |
| E2 | raw log, chains, segments, Merkle, sealing | 4 |
| E3 | `bw-hci` evidence capture + radio guard | 3 |
| E4 | anchoring: Rekor + TSA clients, proofs and checkpoints, fallback providers, bootstrap, outage and epoch policy | 2 |
| E5 | key lifecycle, clock trust | 2 |
| E6 | at-rest key hierarchy, SQLCipher case stores, segment encryption, crypto-shredding, holds | 3 |
| E7 | bundles, Annex B, verify/import, cross-architecture replay | 4 |
| E8 | evidence UI pages | 4 |
| E9 | validation dossier, DPIA, SOP, legal review coordination, HIL evidence tests | 4 |
| | subtotal 29 wk × 1.3 | **≈ 38 wk (~9 mo)** |
| **Total** | | **≈ 110 wk (~26 months)**; at 60 % contingency ≈ 136 wk (~31 months) |

---

## 15. Risks

| Risk | Mitigation |
|---|---|
| Evidence dongle unreliable (user channel, re-acquire) | P0 gate; supported dongle list; link-layer sniffer as an alternative |
| UI rewrite stalls | `bw-ui-core` first; parity checklist; Python remains the product |
| Evidence challenged in court | anchors with transparency, TSA, validation report, explicit support matrix, SOP, external legal review |
| Public log or TSA unavailable or rate-limited | fallback provider; SUSPENDED beyond the window; cadence well below limits |
| Pi 3 too weak | P0 budget; P3 soak gate; Pi 4 minimum for evidence mode if needed (ADR) |
| Product misused for stalking | §10 controls; audit; limits; no federation of watches or IRKs |
| GDPR exposure | legal-basis gate, privacy defaults, DPIA, external review |
| Webview differences | native client for the API; nightly Firefox + desktop E2E |
| Wasm size | per-route budget measured in P0; ADR if exceeded |
| Update channel compromise | TUF, offline root keys, two holders |
| Tauri / Leptos churn | pinned versions; thin components |
| Bus factor 1 / large scope | ADRs, docs first; full scope kept by decision (D1, D3) |

---

## 16. Next steps

1. Record D1–D3 as ADRs (013–015); decide D4.
2. Create the workspace, the PR gate and the `justfile`.
3. Run the P0 spikes: evidence dongle on Pi 3/4 including crash re-acquire, Pi 3 budget, per-route wasm budget, reproducible daemon build.
4. Build the sandboxed fixture exporter and capture golden data.
5. Port `rpa`, `advdecode` and `classifier` with fuzz targets, to get the first green parity run.

---

## Appendix A — Review history

- **Rev 1–2:** initial plan; GPUI replaced by Tauri v2 + Leptos.
- **Rev 3:** ISO 27037, master switch, Python issues, quality gates. Review 1: 18 findings (BLE link type, passive scanning, root vs tamper evidence).
- **Rev 4:** single consistent text. Review 2: 18 findings (BLE inconsistency, adapter ownership, switch contradictions, witness under-specified).
- **Rev 5 (this):** review 3, 23 findings. Blockers fixed:
  - single-adapter fallback dropped; evidence needs a dedicated, bluetoothd-unmanaged dongle
  - "plaintext never on disk" narrowed to an exact scope with controls; one key hierarchy (ADR-011); SQLCipher for all DBs
  - trust roots specified: witness as a transparency log with signed tree heads, out-of-band bootstrap, DEFR hardware keys and revocation list, outage and disagreement go to SUSPENDED with signed `EPOCH` records

  Also added:
  - blinded witness payloads with constant cadence
  - instance custody chain anchored
  - anchors as the time bounds
  - replay pins (build hash, IRKs, no floats, two architectures)
  - limits of one capturing case and of multi-site
  - GDPR legal-basis gate, Art. 11 / 17(3)(e)
  - misuse and operator-safety section
  - reproducible build limited to the daemon
  - per-route wasm budgets
  - native API client in apps
  - FIDO2 for DEFRs
  - TUF updates
  - sandboxed fixture exporter
  - 26 tables
  - importer lifetime aligned with Python availability
  - WCAG 2.2 AA
  - doc owners
  - estimate ~27 months
  - open scope decisions D1–D4
- **Rev 5.1:** maintainer decisions: mobile kept (D1); anchoring = RFC 3161 TSA + Sigstore Rekor with per-case unlinkable anchoring keys, no self-hosted witness (D2); evidence mode not gated (D3); D4 open. Estimate ~26 months.
