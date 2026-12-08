# BlueWatch → Rust: port plan

Status: proposal, revision 4 (single consistent text; both independent reviews folded in, see Appendix A).
Baseline: BlueWatch 2.1.0 (`dfb225d`), Python.

---

## 0. Summary

- Port the whole product to Rust: daemon, radios, storage, API, ear agent.
- One UI codebase, **Leptos (wasm)**. The Rust server serves it as the web app, and **Tauri v2** wraps it for desktop (v3.0) and mobile (v3.1).
- **Evidence mode** supports ISO/IEC 27037 procedures: a master switch, cases, raw capture, an integrity chain with an external witness, chain of custody, and Annex B export. It ships in v3.2, but every hook it needs (raw frames, audit, UTC time, config digest, roles) is built into v3.0, so nothing is retrofitted.
- **Zero tech debt by construction:** one way to do each thing, decisions in ADRs (architecture decision records), no legacy paths, and lean blocking quality gates.
- Python 2.1 is **not patched**. Its known issues are listed (§10) and must not be reproduced.

| Release | Content | Estimate (1 dev, incl. 30 % contingency) |
|---|---|---|
| **v3.0** | Rust backend, `/api/v1` + SSE, Leptos web UI, Tauri desktop app, auth with roles + TOTP, import from 2.1 | ~14 months |
| **v3.1** | Tauri mobile (iOS/Android), remote mode only | ~1.5 months |
| **v3.2** | Evidence mode (ISO/IEC 27037 support), witness, validation dossier | ~9 months |
| **Total** | | **~24–25 months** |

---

## 1. Current system (2.1.0)

Sizes are approximate (`wc -l`).

| Area | Files | Notes |
|---|---|---|
| Daemon | `daemon.py`, `config.py` | asyncio tasks per radio, retention, export |
| Storage | `db.py` (~5.5k), `archive.py` | aiosqlite, WAL, 27 tables, ad-hoc migrations |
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
5. **Time:** newtype `UtcMs` (UTC epoch milliseconds) everywhere. Local time exists only in the UI.
6. **Schema:** a clean v1 schema with forward-only numbered migrations. Each migration is tested from empty and from the previous release.
7. **Config:** one typed struct, validated once at startup, with a digest. The DB holds only user preferences and domain data, never daemon config.
8. **Feature flags:** at most two, `meshtastic` (GPL-3 boundary) and `forensic`. Every combination is tested. Demo and test setups use fakes, not flags.
9. **Unsafe:** `forbid` across the workspace, except `bw-hci` (audited, `// SAFETY:` on every block).
10. **No orphan TODOs:** every `TODO`/`FIXME` carries an issue number. No `#[allow]` without a reason comment.
11. **Temporary code has an expiry date:** the 2.1 import tool is removed in v3.2, tracked by a milestone issue.
12. **Budgets** (size, memory, latency, coverage) can only be loosened by an ADR.

---

## 3. Architecture

```
crates/
  bw-model      DTOs + domain types (serde, no I/O) — shared by server, client, UI
  bw-decode     classifier, AD/sensor/fastpair/LoRaWAN/mesh decoders, RPA/IRK; data tables embedded + versioned
  bw-store      SQLite: rusqlite + refinery, one writer thread + read pool; rollups, retention, archive
  bw-hci        raw HCI user-channel: passive LE scan + H4 capture (only crate with `unsafe`)
  bw-radio-ble  BlueZ via bluer (D-Bus): monitor-mode discovery, GATT probe, adapter power control
  bw-radio-wifi nl80211 via neli; monitor-mode RX capture (radiotap)
  bw-radio-sdr  rtl_433 / rtl_power / hackrf supervisors (tokio::process)
  bw-mesh       Meshtastic protobuf (feature `meshtastic`, GPL-3) + MeshCore codec; serial/TCP
  bw-net        mDNS (mdns-sd), WiGLE, ntfy, site federation, ear protocol
  bw-core       daemon: sensor supervisor, event bus, alerts, crowd, perimeter, rollups
  bw-auth       users, roles, argon2id, TOTP, WebAuthn (conditional), sessions, API tokens
  bw-evidence   (feature `forensic`) cases, raw log, sealing, witness client, custody, audit, bundles
  bw-server     axum: /api/v1 + SSE, static UI, TLS (rustls + rcgen), metrics
  bw-client     typed API client (reqwest native / fetch wasm)
  bw-ui-core    view-models: radar projection, day ring, filters, sorting, alert state
  bw-ui         Leptos CSR app
  bw-app        Tauri v2 shell (desktop v3.0, mobile v3.1)
bins/
  bluewatch          daemon + server
  bluewatch-ear      remote ear agent (static musl aarch64/armv7)
  bluewatch-witness  small append-only witness service (v3.2)
  bluewatch-import   one-shot 2.1 → v1 DB importer (removed in v3.2)
```

### Crate decisions (each has an ADR)
| Need | Choice | ADR |
|---|---|---|
| Async runtime | tokio | 002 |
| HTTP server / client | axum + tower-http / reqwest (rustls) | 003 |
| SQLite | rusqlite (bundled; SQLCipher build for case stores) + refinery; one writer thread fed by a bounded channel; r2d2 read pool; WAL; `synchronous=NORMAL` | 004 |
| BLE | see §4 (bluer + bw-hci, two-adapter design) | 001 |
| Wi-Fi | neli (nl80211) + pcap-file for RX capture | 005 |
| mDNS | mdns-sd | — |
| Crypto | RustCrypto: sha2, ed25519-dalek, aes/ctr (RPA, lorasniff), chacha20poly1305; age for bundle encryption | 006 |
| TLS / certs | rustls + rcgen | — |
| Metrics | metrics + metrics-exporter-prometheus | — |
| Logs | tracing + tracing-subscriber (JSON) | — |
| CLI | clap | — |
| Time | jiff | 007 |
| OpenAPI | utoipa (generated from handlers) | 008 |
| UI | Leptos CSR + MapLibre (lazy) + uPlot (lazy) | 009 |
| App shell | Tauri v2 + keyring plugin + updater plugin | 010 |

### Runtime design
- **Sensor trait:** every radio implements `Sensor` and yields `RawFrame { sensor_id, ts_utc: UtcMs, ts_mono, boot_id, bytes, meta }`. Decoding happens after that, in `bw-decode`. Fakes implement the same trait for tests and demo mode.
- **Event bus:** RawFrame → decode → `Event` → a bounded `broadcast` channel → the writer, the alert engine and SSE. Backpressure is visible in metrics, and frames are never dropped silently (drops are counted).
- **Supervisor:** a task tree with restart backoff and health per sensor (UI lamps, `/api/v1/health`), plus systemd `sd_notify` watchdog.
- **Data tiers:** raw sightings → minute → hour rollups, with retention per tier (§9 defaults). A daily CSV export is kept as a feature.
- **SD-card wear:** batched transactions and checkpoint tuning. Optionally live data goes to tmpfs.

---

## 4. BLE architecture (ADR-001)

Facts this design rests on:
- BlueZ D-Bus discovery always scans **actively**, sending scan requests. The 2.1 scanner relies on this.
- A host adapter only sees **HCI LE Advertising Reports**, already filtered and deduplicated by the controller. That is not link-layer capture.
- Passive scanning needs `LE Set Scan Parameters (passive)` over raw HCI. Doing this reliably needs the **HCI user channel**, which requires bluetoothd not to control that adapter. A plain raw socket next to bluetoothd races with it on scan parameters.

Decision: **two roles, two adapters.**

| Role | Adapter | Stack | Used by |
|---|---|---|---|
| **Monitor** | built-in (e.g. BCM43438 on Pi 3) or any | bluetoothd + `bw-radio-ble` (bluer) | discovery, GATT probe, BLE mesh, adapter power-cycle recovery via D-Bus `Powered` |
| **Evidence** | dedicated USB dongle | `bw-hci` on HCI user channel, exclusive | passive scan; every HCI event captured as pcapng `LINKTYPE_BLUETOOTH_HCI_H4_WITH_PHDR` (201) |

- **Single-adapter fallback:** turning evidence mode ON moves the only adapter to the user channel. Monitor-only BLE features (GATT probe, BLE mesh) are then **suspended** and the UI says so.
- **Data loss is documented:** passive scanning gets no SCAN_RSP, so fewer device names. Evidence views label that.
- **"Raw" is defined** in the docs as "HCI events as delivered by the controller", not link-layer. An optional link-layer sniffer (nRF Sniffer, `LINKTYPE_BLUETOOTH_LE_LL_WITH_PHDR`) may be added later as a separate sensor.
- **Phase 0 spike, an exit gate:** on a Pi 3 with a USB dongle, confirm monitor role and evidence role on separate adapters, plus the single-adapter switch. A second sniffer must see **zero scan requests** from the evidence adapter.

---

## 5. Storage and migration

- **Clean v1 schema:** UTC ms, proper foreign keys, indexes designed from the queries.
- **Monitor DB:** `bluewatch.db` (plain SQLite).
- **Per-case evidence stores** (v3.2, §8): separate SQLCipher databases plus encrypted segment files.
- **`bluewatch-import` tool:**
  - Streams and resumes, shows progress, and can run on another machine.
  - Converts local times to UTC using the recorded or configured timezone.
  - Never writes to the source DB.
  - Tested on real 2.1 DBs, including a ≥ 10 GB one.
- **Passwords are not imported:** the old hashes are SHA-256, so the first login after import sets a new password, using a one-time code printed by the import tool.
- **Parity:** Phase 0 captures fixtures from Python (decoder outputs, API responses on a demo DB). Rust must produce **semantically equal, normalised** results (UTC, v1 shapes, §10 exclusions). The Python-to-v1 response mapping is written once, in the fixture exporter.

---

## 6. Server, API, security

- **API surface:** only `/api/v1/*` plus one SSE stream, `/api/v1/stream`, with typed events. OpenAPI is generated from code. Breaking changes need `/api/v2`, never aliases.
- **Static UI:** served from embedded assets, with a strict CSP (`default-src 'self'`, no inline script).
- **Auth (`bw-auth`):**
  - Passwords: argon2id.
  - Login rate limit: per IP and per account, with backoff.
  - Sessions: stored in SQLite, rotated on login, purged on schedule; "log out everywhere" supported.
  - MFA: **TOTP is the primary method.** WebAuthn/passkeys are offered only when the server has a real hostname and a trusted certificate (WebAuthn needs a secure context and a domain RP ID, and WebKitGTK lacks support).
  - Roles: `admin`, `operator`, `viewer` in v3.0; v3.2 adds `defr`, `des` and `assessor`.
- **Clients:**
  - Web: `SameSite=Strict; HttpOnly; Secure` cookies.
  - App/API: bearer tokens (scoped, revocable).
  - No CSRF token is needed beyond SameSite plus the bearer split.
- **TLS:**
  - HTTPS by default, using a self-signed certificate (rcgen) or an ACME/own certificate.
  - The app trusts the server on first use: it shows the fingerprint, the user confirms, and the app pins it.
  - `/metrics` binds to 127.0.0.1 unless configured otherwise, with a token.
- **Secrets at rest** (ntfy token, WiGLE credentials, IRKs, keys): encrypted with a key from systemd-creds (TPM2 where present) or the OS keyring, or unlocked by a passphrase at boot. Never in a file next to the DB. The API never returns secrets.
- **Ear protocol (Linux `bluewatch-ear`):**
  - TLS with a pinned server certificate.
  - Each ear has an Ed25519 key, enrolled with a one-time code and revocable.
  - Frames are **signed** and carry seq + nonce for replay protection.
  - No mTLS: signatures already authenticate the frames and also travel with the evidence.
- **ESP32 (third-party blesploit firmware):** stays a monitor-only sensor. It cannot sign frames, so in evidence mode it is excluded and labelled non-evidential. Custom firmware is out of scope.

---

## 7. UI: Leptos everywhere, Tauri for apps

| | Web | Desktop (v3.0) | Mobile (v3.1) |
|---|---|---|---|
| Shell | browser, served by `bw-server` | Tauri v2 | Tauri v2 |
| UI code | `bw-ui` | same build | same build |
| Mode | — | remote (one or many daemons) or **local sensor** (starts the `bluewatch` daemon as a sidecar on loopback) | remote only |
| Native | — | tray, OS notifications, file save, deep links, auto-update (signed) | push/local notifications |

- **Pages:** Dashboard, Device Details, Radar, Drone warning, RF, Mesh, Crowd, Ears, Settings (categories with drag and drop). Evidence pages (Cases, Session, Evidence items, Custody, Verify/Import) are added in v3.2.
- **Shared screen logic:** all of it (radar math, day ring, filters, sorting, signal smoothing) lives in `bw-ui-core` with unit tests. Components stay thin.
- **Budgets, enforced in CI:**
  - Initial wasm ≤ **500 KB brotli**. MapLibre and uPlot load lazily per page.
  - Dashboard interactive in ≤ 3 s on a low-end Android device (4× CPU throttle in Playwright).
- **Accessibility:** keyboard navigation, ARIA, and a table fallback for the radar and day rings. Colour-blind safe palette.
- **i18n:** Fluent, English only at first.
- **Cutover:** Python stays the shipping product until every page has reached parity. There is no interim legacy UI in Rust.

---

## 8. Evidence mode — ISO/IEC 27037 support (v3.2)

Sources: ISO/IEC 27037:2012 (cl. 5–7, Annex B), `biblio/ISO27037_DigitalEvidenceforDEFR.pdf`, and Luthfi et al., JOIV 10(4) 2026 (validation and verification bridging 27037 and 27042). Tool validation follows ISO/IEC 27041, and replay and analysis fall under 27042.

### 8.1 Scope and claims
- 27037 is guidance for **people and procedures**, and software cannot be certified against it. BlueWatch provides a **support matrix** (§8.11): what the tool **enforces**, what it **records**, and what stays **procedural**. Docs and UI never say "compliant".
- In 27037 terms BlueWatch is a **live acquisition tool for wireless networked sources** (cl. 7.2). The source is volatile and cannot be re-acquired, so reliability rests on a validated tool, captured raw data, integrity proof and documentation.
- **Threat model:**
  - Integrity is provable up to the **last external anchor** (witness receipt or TSA token).
  - An attacker with root on the device can alter data that has not been anchored yet. The maximum unanchored window bounds this, and it is stated in every report.
  - Physical security, operator competence and legal authority are procedural.

### 8.2 Master switch
One switch per instance. States: `OFF` → `ARMING` → `ON` → `DISARMING` → `OFF`, plus `SUSPENDED`.

| | OFF | ON |
|---|---|---|
| BLE | monitor role | evidence role on its adapter (§4), passive only |
| Other radios | normal | Wi-Fi RX-only monitor interface (no probes, no injection); SDR receive only; mesh TX, ask and discover disabled; ESP32 excluded |
| Capture | decoded data only | raw log + chains + anchoring |
| Deletion | retention as configured | case data held until case expiry (§8.9) |
| UI | normal | persistent banner listing muted and excluded sensors |

**ARMING** (by `defr` or `admin`, with TOTP re-prompt and a reason):
1. An **open case with a legal basis** is required (§8.3). Quick intake takes about a minute.
2. `selfcheck`:
   - the running build hash appears in a published validation report (§8.12)
   - embedded test vectors pass
   - data tables are pinned and their hashes recorded
3. **Clock check (§8.6)** passes.
4. Witness reachable (§8.7).
5. Sensors reconfigured. Each Linux ear acknowledges; ears that don't are excluded and listed.
6. A signed `MODE_ON` record is written: case, who, when, where, reason, selfcheck, clock, sensor inventory, config digest. Then an automatic **Snapshot now**: live state is captured first, per 6.8.

If any step fails, the switch stays `OFF` and the reason is shown. There is no forced or unvalidated ON.

**DISARMING** (same role, TOTP and reason): seal open segments, anchor the final heads, write `MODE_OFF`, verify the chains, then restore monitor configuration. Data stays held under its case.

**After a reboot or crash while ON:** the instance re-runs steps 2–4.
- On success, it resumes `ON` and writes a `GAP` record (downtime, boot_id change).
- On failure, it enters `SUSPENDED`: no capture, held data intact, a banner shown. A `defr` resolves it.

**Other rules:**
- Settings that would weaken evidence mode are refused while ON. An override is a `CHANGE` custody record with a justification, and needs TOTP.
- Each site has its own switch. A remote site is shown but cannot be flipped without its own credentials.
- Interfaces: `/api/v1/forensic`, SSE `forensic_state`, `bluewatch forensic on|off|status`, a desktop tray item, a metric gauge.

### 8.3 Cases
- **Fields:** id (UUID), title, authority (name, address), legal basis, purpose, jurisdiction profile, assigned DEFR/DES, **expiry date**, minimisation filters (zones, device classes, time window), briefing notes (Markdown).
- **Changes to a case** are custody events. Only one case can be **capturing** at a time per instance. Others can be open for review.

### 8.4 Capture formats (raw log, per sensor)
| Source | Format |
|---|---|
| BLE (evidence adapter) | pcapng, `LINKTYPE_BLUETOOTH_HCI_H4_WITH_PHDR` (201) |
| Wi-Fi | pcapng, radiotap (127), RX-only monitor interface |
| rtl_433 | JSONL, `bw-raw/rtl433 v1` (rtl_433 version + its JSON output, unchanged) |
| Mesh / LoRa | JSONL, `bw-raw/mesh v1` (radio params, base64 raw frame, decoder version) |
| Linux ears | the ear's own signed frames (any of the above), wrapped with signature + seq |

Each `bw-raw` format has a written spec in `docs/formats/`. Wireshark and tshark can read the pcapng sources directly.

### 8.5 Integrity
- **Record:** `h_i = SHA-256("bw.rec.v1" ‖ CBOR_canonical{prev: h_{i-1}, seq, ts_utc, ts_mono, boot_id, sensor_id, payload})`. There is **one chain per sensor**. The head is written in the same transaction as the record.
- **Segment** (per sensor, at 5 min or 64 MB): a Merkle tree whose **leaves are the record hashes**. The segment manifest holds the Merkle root, the first and last chain head, the file SHA-256 and the record count. It is signed with the device key.
- **Session root:** a Merkle tree over the segment-manifest hashes from all sensors, recomputed at every seal.
- **Hash algorithm:** SHA-256 only. Encoding is canonical CBOR with domain tags.

### 8.6 Clock trust
- **Accepted sources:**
  - chrony with **NTS-authenticated** servers, or
  - GPS + PPS **cross-checked** against NTS, agreeing within 1 s. GPS alone is refused, because spoofing is in scope for an RF tool.
- **Thresholds:** |offset| ≤ 100 ms at ARMING (configurable up to 1 s). Drift is monitored, and records go `clock_untrusted` beyond 1 s.
- **Recorded per session:** source, stratum, offset, and every step or slew event. Linux ears report their own offsets, recorded at ingest.
- **No RTC on Pi 3:** ARMING and resume are blocked until the clock is synced.

### 8.7 External anchoring: witness and TSA
- **Witness protocol (`bluewatch-witness`):**
  - The device sends `{device_id, case_id, sensor_id, seq, head, session_root, ts}`, signed.
  - The witness checks that the head **extends** the last head it receipted for that sensor, appends it to its own hash-chained log, and returns a signed receipt `{received_at, entry_hash, witness_sig}`.
  - Both sides store the receipt.
- **Cadence:** every ≤ 60 s while ON. The maximum unanchored window defaults to 5 min. Going over it raises an alarm and writes an `ANCHOR_GAP` custody event.
- **Witness classes:**
  - **independent**: run by the authority, the client or a third party, on infrastructure the operator does not control
  - **self**: another site of the same operator, allowed but labelled non-independent in every report
- **Disagreement:** if a head does not extend the receipted head, that is an integrity alarm. The segment is flagged, a custody event is written, and capture continues on a new chain epoch.
- **TSA:** RFC 3161 over the session root, batched (hourly and at seal). The TSA is configurable, including qualified eIDAS TSAs, and its policy OID and certificate chain are stored. Offline: anchoring relies on the witness, and the report states that no TSA token exists for the period.

### 8.8 Keys
- **Device key** (Ed25519):
  - Created when evidence mode is enrolled.
  - Its public key is registered with the witness and signed by the enrolling DEFR's key, which forms the **enrolment certificate**.
  - Stored via systemd-creds/TPM2 where available, otherwise encrypted with a boot passphrase.
- **Rotation:** a custody event signed by the old and new key, registered with the witness.
- **Compromise:** a revocation is published to the witness with a compromise time. Segments after that time are flagged.
- **Loss:** existing evidence stays verifiable with the published public key. Signing new evidence needs re-enrolment.
- **No key escrow** for the device key. Exporting a case public key bundle is supported.

### 8.9 Chain of custody, audit, holds, disposal
- **Custody events** (6.1):
  - Kinds: `IDENTIFIED`, `ACQUIRED`, `SEALED`, `ANCHORED`, `VERIFIED`, `CHECKED_OUT`, `CHECKED_IN`, `COPIED`, `EXPORTED`, `TRANSFERRED`, `IMPORTED`, `CHANGE`, `ANCHOR_GAP`, `GAP`, `HOLD_RENEWED`, `DISPOSED`.
  - Fields: evidence id, actor, UTC + monotonic time, location (site/GPS), purpose, authority reference, justification.
- **Audit:** every user and system action, hash-chained, in monitor mode too.
- **Append-only:** triggers on the custody, audit and raw-index tables. Corrections are new records that reference the old ones.
- **Hold:** case data is held until the **case expiry**. Renewing the hold is an explicit custody event. There is no indefinite hold.
- **Disposal by crypto-shredding:**
  - Each case has a data key (DEK, XChaCha20-Poly1305) that encrypts the case SQLCipher DB, including its WAL, and the segment files **before they reach disk**. Plaintext never touches disk.
  - The DEK is wrapped by the device KEK and by a DEFR recovery key.
  - Disposal destroys every wrapped copy of the DEK and writes a `DISPOSED` tombstone to the instance-level custody log, which lives outside the case store.
  - Replicas and backups only ever hold ciphertext, so disposal covers them too.
  - **Exported bundles** carry the DEK re-wrapped for the recipient. After export they are outside the operator's shredding control, which the export event and Annex B report state.

### 8.10 Export, transfer, import
- **Bundle:**
  - raw segments
  - manifests and receipts
  - TSA tokens
  - custody and audit extracts
  - session documents
  - public keys and enrolment certificate
  - pinned data-table hashes
  - validation report reference
  - **Annex B report** (HTML + PDF)
  - encrypted to the recipient (age X25519)
- **Annex B content:**
  - authority name and address
  - DEFR authorisation, training and qualification statement
  - purpose
  - actions taken, and who did what and when
  - chain of custody
  - list of items acquired and excluded, with justifications
  - methods and tools, with build hash and validation report
  - optional expert-witness acknowledgement and court order reference
- **Verify before analysis** (the bridge to 27042): `bluewatch verify` re-hashes everything and checks signatures, receipts and TSA tokens. Analysis views and exports refuse any case that is not verified. The receiving side imports, verifies, and records `IMPORTED` + `VERIFIED`.
- **Replay** (5.3.3): `bluewatch replay <bundle>` rebuilds the decoded view, and the digest is computed over a **canonical export** (sorted CBOR rows), not over SQLite files. Data tables (OUI, company IDs, Fast Pair) are pinned and their hashes recorded per session, and runtime refresh is disabled while ON.

### 8.11 Support matrix
Type: **E** = enforced by the tool, **R** = recorded by the tool, **P** = procedural (outside the tool).

| Clause | Requirement | BlueWatch | Type | Test |
|---|---|---|---|---|
| 5.1 | prioritisation before tasking | case intake fields for evidential value, timeliness, cost | R | `case_intake_required` |
| 5.2 | relevance / reliability / sufficiency; validated processes; document actions | relevance tag + justification per item; selfcheck gate; audit | E/R | `arming_requires_selfcheck` |
| 5.3.1 | sufficiency | session report: observed vs in-scope totals, filters applied | R | `sufficiency_report_snapshot` |
| 5.3.2 | auditability | hash-chained audit; read-only `assessor` role | E | `audit_chain_verifies` |
| 5.3.3 | repeatability | replay with canonical digest; pinned tables and config digest | E | `replay_digest_stable` |
| 5.3.4 | reproducibility | open formats (§8.4) with specs; tshark compatibility | E | `pcapng_tshark_parses` |
| 5.3.5 | justifiability | mandatory justification on scope changes, exclusions, overrides | E | `justification_required` |
| 5.4.1 | minimise handling; account for changes | originals read-only; analysis on verified copies; `CHANGE` records | E | `original_never_opened_rw` |
| 5.4.2 | identification incl. volatility, hidden evidence | sensor inventory with serials; volatility class per source; RPA/identity-merge flags | R | `inventory_snapshot` |
| 5.4.3 | collect vs acquire; document exclusions | physical item records (serials, photos); exclusion list | R/P | `exclusion_needs_reason` |
| 5.4.4 | least intrusive; verified copies; document unverifiable cases | passive radios (§4, §8.2); hashes at capture; verify on copy; "unverifiable" status with reason | E | `evidence_adapter_no_scan_req` (HIL) |
| 5.4.5 | preservation, confidentiality | chains, anchors, encryption at rest, holds | E | `tamper_detected`, `plaintext_never_on_disk` |
| 6.1 | chain of custody | custody events (§8.9) | E | `custody_fields_complete` |
| 6.2, 6.9 | site security, packaging, transport | checklists and fields only | P/R | — |
| 6.3, 6.4 | roles, competence (Annex A) | roles + competence statement per user | E/R | `role_matrix` |
| 6.5 | reasonable care | watchdog seals on low disk or power events | E | `fault_power_cut_seals` |
| 6.6 | documentation; clock vs reliable source; identifiers | clock record (§8.6); serials; audit | E/R | `clock_gate` |
| 6.7 | briefing | briefing notes in case | R/P | — |
| 6.8 | volatility first | automatic Snapshot now at ON | E | `snapshot_first_segment` |
| 7.2 | networked/wireless: don't introduce pairing-changing devices; live acquisition | no TX, no GATT, no pairing while ON | E | `radio_guard_blocks_tx` |
| Annex B | transfer documentation | generated in every bundle | E | `annex_b_snapshot` |
| 27041 | tool validation | per-release validation report (§8.12) | R/P | release checklist |
| 27042 bridge | verify before analysis | verify gate | E | `analysis_requires_verify` |

### 8.12 Validation dossier (`docs/iso27037/`)
- A **validation report per release** and per supported hardware set (Pi 3/4/5 + listed dongles), bound to the **reproducible build hash** and published with the release. It covers known-input tests (signal generator / recorded captures → expected records), error rates, and known limits: controller filtering, no SCAN_RSP in passive mode, channel-hopping misses, Apple random MACs.
- Operator SOP template, Annex A competence checklist, DPIA template (§9), threat model (§8.1), format specs.

---

## 9. Privacy and GDPR

- **Monitor mode is processing of personal data too:** third parties' MACs, names and presence patterns. The operator is the controller.
  - A first-run wizard records the operator's purpose and legal basis and shows a privacy notice text to adapt.
  - A **DPIA template** covers monitor mode, site federation and evidence mode.
- **Retention defaults:**

  | Data | Kept |
  |---|---|
  | raw sightings | 30 days |
  | minute rollups | 90 days |
  | hour rollups | 1 year |
  | unknown devices with no activity | removed after 90 days |

  All are configurable.
- **Minimisation:** zone and class filters apply at capture. Exports and federation use **keyed hashes** (HMAC, salt rotated monthly) for unknown devices. The docs call this pseudonymisation, not anonymisation.
- **Data subject requests:** search, export and delete by MAC or identity in monitor data. Case data follows the case hold and disposal rules (§8.9), with the legal basis recorded.

---

## 10. Known issues in Python 2.1 — not to be reproduced

Python is not patched. Parity tests exclude these behaviours explicitly.

| # | Issue (2.1) | Where | Rust design |
|---|---|---|---|
| S1 | password = salted single SHA-256 | `webapp/server.py:131,232` | argon2id; no legacy verifier; reset at import (§5) |
| S2 | no login rate limit | `server.py` login | §6 |
| S3 | in-memory sessions, never purged | `server.py:264,435` | §6 |
| S4 | over-the-air strings (BLE names, SSIDs, mesh text) inserted via `innerHTML` (~98 uses vs ~83 escapes) | `webapp/templates.py` | Leptos auto-escaping; no raw HTML; strict CSP |
| S5 | no CSRF protection / cookie flags found | `server.py` | SameSite=Strict cookies + bearer tokens (§6) |
| S6 | secrets and IRKs in plaintext in the DB | `db.py` | §6 secrets at rest |
| S7 | UI + metrics on 0.0.0.0 over HTTP, metrics without auth | `daemon.py:131`, `prometheus.py:93` | §6 |
| C1 | naive local `datetime.now()` (~40 in `db.py`, ~28 in `server.py`) | many | `UtcMs` everywhere; DST tests |
| C2 | `create_task` without references or supervision | `daemon.py` | supervisor (§3) |
| C3 | broad `except Exception` swallowing | server, meshlog, db, daemon | principle 4 |
| C4 | ad-hoc `ALTER TABLE` migrations, no version | `db.py:700–734` | refinery, numbered |
| C5 | SQL with interpolated identifiers | `db.py` | static SQL only; identifiers from enums |
| C6 | new connection per call (~147 sites), many writers | `db.py` | single writer + read pool |
| C7 | active scanning only; GATT connects to strangers | `scanner.py`, `active_scan.py` | §4; GATT probe opt-in, never in evidence mode |

---

## 11. Quality gates

### 11.1 PR gate — blocking, target ≤ 15 min
- `cargo fmt --check`, `taplo`, `leptosfmt --check`, `typos`
- `clippy -D warnings` with a **curated deny list**: `unwrap_used`, `expect_used`, `panic`, `todo`, `dbg_macro`, `print_stdout`, `indexing_slicing` + `arithmetic_side_effects` (decoders only), `let_underscore_must_use`, `cast_possible_truncation`. No blanket `pedantic`.
- rustc: `unsafe_code = forbid` (except `bw-hci`), `missing_docs` on `bw-model` and `bw-client` only, `unused_crate_dependencies`
- `cargo-deny` (licences, GPL only behind `meshtastic`; advisories; bans; sources) and the dependency-direction check
- `cargo nextest`: unit + property (bounded cases) + integration, plus doctests
- **Fuzz smoke:** 30 s per decoder target that the PR touches
- `wasm-bindgen-test` (headless Chromium) for `bw-ui`
- Playwright **Chromium smoke**: login, dashboard, device details, SSE live update
- Coverage (`cargo-llvm-cov`) may not drop. Floor 80 % on `bw-decode`, `bw-store`, `bw-ui-core`, and `bw-evidence` from v3.2.
- Wasm size budget, OpenAPI diff (breaking change fails), migration test (empty → head, previous release → head)

### 11.2 Nightly — non-blocking, failures triaged within 48 h
- **Fuzzing:** long runs of all targets; crashes become regression tests.
- **Browsers:** Playwright on Chromium + Firefox with the full flow set, plus axe accessibility checks.
- **Build matrix:** `cargo-hack` feature powerset (2 flags, 4 combinations); cross builds for aarch64, armv7 and x86_64; Tauri desktop bundles.
- **Security scans:** `cargo-audit`, `trivy` on the image, OWASP ZAP baseline, `testssl.sh`.
- **Benchmarks:** `iai-callgrind` instruction counts, where a regression over 10 % opens an issue; `criterion` for trends.
- **Server:** `schemathesis` against the generated OpenAPI.
- **Fault injection:** disk full, kill -9 mid-segment, clock jump, SQLite busy, ear disconnect, witness/TSA offline.
- **Concurrency:** `loom` models for the writer and the switch state machine.

### 11.3 Weekly / monthly
- **Weekly:** hardware-in-the-loop on a self-hosted Pi 3 + Pi 4 with BLE dongle, RTL-SDR and LoRa board. Checks: scanning, recovery, and **zero scan requests** in evidence mode, verified by a second sniffer.
- **Monthly:** `cargo-mutants` report on `bw-decode`, `bw-store` and `bw-evidence`, reviewed rather than gated.

### 11.4 Pre-release, blocking for the release
- HIL pass, a 72 h soak on a Pi 3 (flat memory, no FD leak, RSS within budget)
- Install and upgrade on clean Raspberry Pi OS and Debian, import of a real 2.1 DB
- Reproducible build check, SBOM (CycloneDX), signed artifacts
- Validation report (from v3.2)

### 11.5 Test layout
| Level | Tools | Location |
|---|---|---|
| Unit | nextest, rstest, insta | in-module |
| Property | proptest, proptest-state-machine (switch, holds, chains) | `tests/prop_*` |
| Fuzz | cargo-fuzz, corpus in repo | `fuzz/` |
| Golden / parity | insta + Python fixture exporter | `tests/golden/` |
| Integration | real SQLite, pty serial, fake sensors | `crates/*/tests/` |
| Service / API | `tower::ServiceExt`, schemathesis | `crates/bw-server/tests/` |
| Replay | canonical digest harness | `tests/replay/` |
| E2E web | Playwright | `e2e/web/` |
| E2E desktop | `tauri-driver` (Linux, Windows) | `e2e/app/` (nightly) |
| HIL | self-hosted runner | `hil/` |

Deferred to v3.1: WebKit Playwright, visual regression, mobile E2E (Appium).
Every bug fix includes a test that failed before it. Every §8.11 row names a test, and a script checks that the named test exists.
Local = CI: a `justfile` exposes `just pr`, `just nightly` and `just hil`. Toolchain pinned with `rust-toolchain.toml`, sccache for caching.

---

## 12. Release, rollout, rollback, operations

- **Versioning:** semver, with `stable` and `beta` channels.
- **Signing:**
  - Artifacts are signed with minisign, and the Tauri updater has its own key.
  - Signing keys live on hardware tokens with **two holders**. The custody procedure is documented.
- **Artifacts:**
  - static binaries (aarch64, armv7, x86_64)
  - `.deb`
  - Docker image (distroless; bluez on the host via D-Bus; HCI user channel needs `CAP_NET_ADMIN` + device passthrough)
  - Tauri bundles
- **Rollout:**
  1. Beta.
  2. Shadow run: Rust and Python on the same host, Rust on a copy of the imported DB, for 2 weeks, comparing alerts and rollups.
  3. Stable.
- **Rollback:** the import is non-destructive, and the original 2.1 DB is untouched. Rolling back means stopping Rust and starting Python 2.1 on the original DB. Data captured after cutover is lost to Python. This is documented and mitigated by the shadow run. Python 2.1 stays **installable, not maintained**, for 2 Rust releases.
- **Backup and restore:**
  - Monitor DB: SQLite online backup on a schedule.
  - Evidence stores: ciphertext replication (restic, append-only repo).
  - Restore is followed by `bluewatch verify`.
- **Docs (mdBook):** user guide, operator SOP (evidence), API (rendered OpenAPI), ADRs, formats, threat model, DPIA template.
- **Ownership:**
  - One maintainer, so bus factor 1. Mitigated by ADRs, docs written first, `just` reproducibility and a documented HIL rig.
  - Recruiting a second maintainer is a goal before v3.2.

---

## 13. Phases and estimate (one developer, serial)

| Phase | Content | Weeks |
|---|---|---|
| **v3.0** | | |
| P0 | workspace, CI PR gate, ADRs 001–010, fixture exporter, **spikes**: two-adapter BLE on Pi 3, Pi 3 memory/CPU budget, wasm size | 3 |
| P1 | `bw-model`, `bw-decode` + tests + fuzz targets | 4 |
| P2 | `bw-store`, v1 schema, `bluewatch-import` | 4 |
| P3 | sensors (`bw-radio-*`, `bw-hci` basic, `bw-mesh`, `bw-net`), `bw-core`, `bluewatch-ear`; exit gate: Pi 3 soak | 8 |
| P4 | `bw-auth`, `bw-server` (`/api/v1`, SSE, TLS, OpenAPI) | 5 |
| U1–U2 | `bw-client`, `bw-ui-core` | 4 |
| U3 | Leptos pages to parity | 10 |
| U4 | Tauri desktop (sidecar, tray, updater, TOFU pinning) | 3 |
| Q | nightly/HIL infrastructure, E2E suites | 3 |
| D | docs, release process, signing | 2 |
| R | beta + shadow run + cutover | 2 |
| | subtotal 48 wk × 1.3 | **≈ 62 wk (~14 mo)** |
| **v3.1** | Tauri mobile (remote mode, notifications, store builds), WebKit E2E, visual regression | 5 × 1.3 ≈ **6.5 wk** |
| **v3.2** | | |
| E1 | master switch + cases + roles `defr`/`des`/`assessor` | 3 |
| E2 | raw log, chains, segments, Merkle, sealing | 4 |
| E3 | `bw-hci` evidence capture complete + radio guard on all sensors | 3 |
| E4 | `bluewatch-witness` + anchoring + TSA batching | 4 |
| E5 | keys (enrolment, rotation, revocation), clock trust | 2 |
| E6 | SQLCipher case stores, DEK wrapping, crypto-shredding, holds | 3 |
| E7 | bundles, Annex B, verify/import, replay | 4 |
| E8 | evidence UI pages | 4 |
| E9 | validation dossier, DPIA, SOP, HIL evidence tests | 4 |
| | subtotal 31 wk × 1.3 | **≈ 40 wk (~9 mo)** |
| **Total** | | **≈ 109 wk (~24–25 months)** |

---

## 14. Risks

| Risk | Mitigation |
|---|---|
| Passive HCI on the Pi 3 / dongles misbehaves | Phase 0 spike is a go/no-go gate; supported dongle list; link-layer sniffer as an alternative sensor |
| UI rewrite stalls (largest item) | `bw-ui-core` first; page-by-page parity checklist; Python remains the product meanwhile |
| Evidence weight challenged in court | independent witness + TSA; validation report per release; explicit claims (support matrix); SOP |
| No independent witness available to the operator | label as "self" witness; report states it; recommend a hosted witness |
| Pi 3 too weak (rtl_433 + hashing + SQLite) | P0 budget spike; P3 soak exit gate; Pi 4 minimum for evidence mode if needed (ADR) |
| GDPR exposure | DPIA templates, short retention, minimisation at capture, holds with expiry |
| Webview differences (WebKitGTK, WKWebView) | CSP-safe baseline features; nightly Firefox + desktop E2E |
| Tauri / Leptos API churn | pinned versions; thin components over `bw-ui-core` |
| Import fails on odd 2.1 DBs | resumable importer; corpus of real DBs; source never modified |
| Bus factor 1 | docs, ADRs, reproducible tooling; second maintainer before v3.2 |

---

## 15. Next steps

1. Create the workspace with the PR gate (§11.1) and `justfile`.
2. Write ADRs 001–010 (§3), with ADR-001 marked "pending spike".
3. Run the P0 spikes: two-adapter BLE on a Pi 3 with a second-sniffer check, the Pi 3 budget, and the wasm budget.
4. Write the fixture exporter (`tools/`) and capture golden data from 2.1.
5. Port `rpa`, `advdecode` and `classifier`, with fuzz targets, to get the first green parity run.

---

## Appendix A — Review history

- **Rev 1–2:** initial plan; GPUI replaced by Tauri v2 + Leptos (GPUI has no web or mobile target).
- **Rev 3:** ISO/IEC 27037 section, master switch, list of Python issues, quality gates. First independent review: 18 findings (3 blockers: BLE link type, passive scanning, root vs tamper evidence).
- **Rev 4 (this):** second independent review: 18 findings (4 blockers: BLE inconsistency, adapter ownership, master-switch contradictions, witness under-specified). Everything is folded into the body text, and there is no override section. Main changes:
  - two-adapter BLE design
  - witness protocol and TSA batching
  - key lifecycle and clock trust thresholds
  - encryption of case data before it reaches disk
  - TOTP as the primary MFA
  - lean blocking PR gate
  - ESP32 excluded from evidence mode
  - GDPR for monitor mode
  - rollout and rollback
  - estimate recomputed (~24 months, evidence mode in v3.2)
