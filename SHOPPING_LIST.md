# Shopping list: hardware for the remaining P0 spikes

What to buy to finish the hardware spikes in `docs/p0/`. Sorted by priority. No prices: check
current offers. Before buying a sniffer, check that the tool's current release still supports
that exact board.

Already on hand: Raspberry Pi 4 Model B, ASUS USB-BT500 (Realtek RTL8761BU, BT 5.1), MacBook.

## 1. Finish S01 (dongle ownership and passivity)

| Item | Why | Notes |
| ---- | --- | ----- |
| **Nordic nRF52840 Dongle (PCA10059)** | Reference LE sniffer: confirms zero scan requests, measures capture loss (S01 step 8) | Runs Nordic's *nRF Sniffer for Bluetooth LE* with Wireshark. One dongle follows one advertising channel at a time; **buy 3** to cover channels 37, 38 and 39 at once for the capture-loss measurement. |
| *or* **Sonoff ZBDongle-P (TI CC2652P)** | Same job, using the open-source *Sniffle* firmware | Alternative to the nRF dongle. Sniffle can hop advertising channels and has good extended-advertising support. One is enough to start. |
| **Second USB Bluetooth dongle, different chipset: CSR8510 A10 (BT 4.0)** | S01 needs ≥ 2 dongle models; this one also exercises the legacy-command path on a BT 4.x controller | Buy a known brand: many cheap "CSR" dongles are clones that the kernel handles badly. |
| *optional* **Broadcom BCM20702 dongle (e.g. ASUS USB-BT400)** | A third chipset, for the supported-dongle list | Only if you want more coverage than the S01 minimum. |
| **Raspberry Pi 3 Model B+** with its 5 V / 2.5 A micro-USB power supply and a microSD card | S01 must also run on a Pi 3; S06 and S02 need one too | Get the B+, not the older B: S06 names the B+. |
| **Official Raspberry Pi 4 power supply (5.1 V / 3 A, USB-C)** | The Pi restarted unexpectedly once, and its links dropped during the runs | Only if the Pi is powered from the Mac today. A bad supply skews takeover timings and resets the dongle. |
| *maybe* **USB hub with per-port power switching (supported by `uhubctl`)** | A real unplug (VBUS off) instead of the `authorized` toggle, 100 times, scripted | **Try first without buying:** `uhubctl` can switch power to all of the Pi 4's USB ports together. If that is enough for the test, no hub is needed. Otherwise pick a hub from `uhubctl`'s list of compatible hubs. |

The BR/EDR page and inquiry check needs no purchase: a phone or the Mac can page and inquire
while the sniffer and `btmon` watch.

## 2. Other P0 hardware spikes

| Spike | Item | Notes |
| ----- | ---- | ----- |
| S02 TPM on Pi | **SPI TPM 2.0 module for the Pi header, Infineon SLB 9670 or SLB 9672** | Fits both the Pi 4 and the Pi 3. Check that the module's EK certificate is provisioned (S03 checks that too). |
| S03 TPM on x86 | An x86 PC with firmware TPM or discrete TPM 2.0 | Any recent PC or laptop. Nothing to buy if you have one. |
| S04 smartcards | **YubiKey 5** (firmware ≥ 5.2.3; current stock is newer) and **Nitrokey 3** as the candidate second family | S04 looks for a second card family with on-card key attestation; the Nitrokey 3 is the first candidate to test. |
| S05 mesh, no TX | **One Meshtastic node and one MeshCore node** (two LoRa boards that run both firmwares, for example Heltec LoRa 32 V3, **in your region's band: EU868**) | Plus an **RTL-SDR** (e.g. RTL-SDR Blog V4) to watch the LoRa band for transmissions, and a **USB Wi-Fi adapter with monitor mode** for the Wi-Fi side. The BLE side uses the S01 sniffer. |
| S06 Pi 3 budget | The Pi 3 Model B+ from section 1 | |
| S12 key survives a restart | Nothing | Runs on the Pi 4 you have. |

## Suggested order

1. nRF52840 dongles (or a Sonoff CC2652P) and a CSR8510 dongle: these close most of S01.
2. Pi 3 Model B+ (S01, S06, S02) and the Pi 4 power supply.
3. SPI TPM module (S02, S03).
4. YubiKey 5 and Nitrokey 3 (S04).
5. LoRa boards, RTL-SDR and Wi-Fi adapter (S05).
