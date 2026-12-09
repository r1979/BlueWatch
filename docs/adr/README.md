# Architecture decision records

Every architectural choice is recorded here (plan §2.2). Changing a choice means a new ADR that supersedes the old one.

| ADR | Title | Status |
|---|---|---|
| [001](001.md) | BLE stacks: bluer for monitor, bw-hci user channel on a dedicated dongle for evidence | accepted |
| [002](002.md) | Async runtime: tokio | accepted |
| [003](003.md) | HTTP: axum + tower-http; client reqwest with rustls | accepted |
| [004](004.md) | Storage: rusqlite with bundled SQLCipher, refinery migrations | accepted |
| [005](005.md) | Wi-Fi: neli + pcap-file | accepted |
| [006](006.md) | Crypto primitives: RustCrypto and age | accepted |
| [007](007.md) | Time: jiff and the UtcMs newtype | accepted |
| [008](008.md) | OpenAPI: utoipa | accepted |
| [009](009.md) | UI: Leptos CSR, MapLibre and uPlot per route | accepted |
| [010](010.md) | App shell: Tauri v2 | accepted |
| [011](011.md) | Encryption at rest for evidence stores | accepted |
| [012](012.md) | Update security: TUF | accepted |
| [013](013.md) | D1: mobile (v3.1) is kept | accepted |
| [014](014.md) | D2: anchoring by RFC 3161 TSA plus Sigstore Rekor | accepted |
| [015](015.md) | D3: evidence mode built unconditionally | accepted |
| [016](016.md) | DEFR signing and key wrapping: attestable OpenPGP cards | accepted |
| [017](017.md) | Anchoring client: bw-anchor | accepted |
| [018](018.md) | D5: no fork-detection claim | accepted |
| [019](019.md) | D6: evidence mode requires a TPM 2.0 | accepted |
| [020](020.md) | D7: case-key escrow 2-of-n, n ≥ 3 enforced | accepted |
| [021](021.md) | D8: no automatic resume after a host reboot | accepted |
| [022](022.md) | D9: only attestable cards | accepted |
| [023](023.md) | D10: wired or cellular uplink for evidence hosts | accepted |
| [024](024.md) | At-rest key provider | accepted |
| [025](025.md) | Fuzzing: cargo-fuzz on a pinned nightly, outside the workspace | accepted |
| [026](026.md) | Only bluewatch-hci links bw-hci | accepted |
| [027](027.md) | Coverage floor for bw-model | accepted |
| [028](028.md) | Valid range of UtcMs | accepted |
| [029](029.md) | Python 2.1 regex rules as hand-written matchers; generated classifier tables | accepted |

D4 (nightly tooling depth: loom, mutation testing, iai, ZAP) is still open and has no ADR yet.
