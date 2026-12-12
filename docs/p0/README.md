# Phase 0 spikes

Spikes from `RUST_PORT_PLAN.md` §14 and §16. Each file has the setup, procedure and exit criteria; the **Result** section is filled in when the spike runs. A spike that fails its exit criteria leads to an ADR or a plan change before P1.

| Spike | Topic | Needs hardware | Status |
|---|---|---|---|
| [S01](s01.md) | Evidence dongle ownership and passivity | yes | in progress (Pi 4, one dongle done; needs sniffer, 2nd dongle, Pi 3) |
| [S02](s02.md) | TPM 2.0 on Raspberry Pi (SPI module) | yes | not run |
| [S03](s03.md) | TPM on x86 and EK certificates | yes | not run |
| [S04](s04.md) | OpenPGP cards with on-card key attestation | yes | not run |
| [S05](s05.md) | Meshtastic and MeshCore over serial, no TX | yes | not run |
| [S06](s06.md) | Pi 3 resource budget | yes | not run |
| [S07](s07.md) | Per-route wasm budget | no | done (throttled timing in U1) |
| [S08](s08.md) | Reproducible daemon build | no | done locally (cross-host CI pending) |
| [S09](s09.md) | STREAM construction for chunked AEAD | no | done |
| [S10](s10.md) | TSA survey | no | done (terms open) |
| [S11](s11.md) | Sigstore public-good confirmation | no | partly done (operator contact open) |
| [S12](s12.md) | Key survives a daemon restart | yes | done on Pi 4 with the user keyring (stock kernel lacks persistent keyrings); dedicated-user check open |
| [S13](s13.md) | Sandboxed fixture exporter | no | done |
