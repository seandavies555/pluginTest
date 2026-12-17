# Lab.gruppen / Lake PLM 20K44 Integration Guide

This document summarizes how Audai can run **out-of-band (non-inline)** room correction with Lab.gruppen **PLM 20K44** amplifiers over a single Ethernet network, what is already built in this repository, why live EQ control requires either manufacturer documentation or a brief packet capture, and the exact steps to complete `crates/audai-lake` once hardware is available.

---

## 1. Target Signal Flow (PC Out of the Audio Path)

Moving EQ onto the PLM 20K44 keeps the PC completely out of the live PA audio path so a PC crash, reboot, or audio buffer glitch causes **zero audio dropout**:

```text
Console ──(Dante/AES67)──► PLM 20K44 (Hardware EQ) ──► Speakers ──► Room ──► Mic
   │                                                                          │
   └────────(Dante/AES67 tap: Ref)──────► Audai PC ◄──────(Dante/AES67: Mic)──┘
                                             │
                                      (UDP Ethernet: PEQ)
                                             ▼
                                         PLM 20K44
```

- **Single NIC support:** PLM 20K44 carries Dante/AES67 audio, PTPv2 clock sync, SAP discovery, and Lake UDP control on its **Primary** Ethernet port over the same IP subnet. One wired Gigabit NIC on the PC handles both audio (~2.4 Mbps per stereo 48 kHz L24 stream) and control traffic cleanly (with standard Dante switch settings: IGMP snooping + DSCP QoS prioritizing PTPv2 `EF/46` and RTP audio `CS4/34`).

---

## 2. What Is Already Implemented in Audai

| Layer | Crate / Files | Status |
| :--- | :--- | :--- |
| **Dante via DVS (WDM / ASIO / CoreAudio)** | `crates/audai-app/src/audio_io.rs` | Done — runtime API switcher (`WASAPI`, `ASIO`, `CoreAudio`, `ALSA`), universal sample-format conversion (`F32`/`I16`/`I24`/`I32`/`U16`/`F64`, required for DVS ASIO `I32`), multi-channel `L`/`R` pickers, and single-device combined input streams. |
| **Direct Pure-Rust AES67 (No DVS)** | `crates/audai-aes67/` | Done — RFC 3550 RTP (`L24`/`L16` @ 48 kHz, 1 ms packets), RFC 2974 SAP / RFC 4566 SDP discovery & announcement, IEEE 1588-2008 PTPv2 Grandmaster sniffer (`224.0.1.129:320` + passive SAP SDP fallback), and cross-platform IPv4 NIC dropdown (`if-addrs`). |
| **Non-Inline Engine + PA Safety** | `crates/audai-engine/src/hardware.rs`, `rt.rs`, `bg.rs` | Done — `ProcessingTarget::ExternalHardware` leaves reference audio bit-exact untouched, exposes `HardwareEqSink`, enforces cut-only boost caps (`max_boost_db`), rate-limiting, explicit arming, and longer network/amp settling margins. Verified end-to-end against a simulated `Virtual PLM 20K44` in `crates/e2e-test/src/main.rs` (`[5/6]`). |
| **Hardware Safety UI** | `crates/audai-ui/src/top_bar.rs`, `settings.rs` | Done — `Arm HW` toggle, status/push-count badge, `HW Boost Cap`, and `Push Interval` sliders (automatically shown when `ProcessingTarget::ExternalHardware` is active). |
| **PLM 20K44 Network Client** | `crates/audai-lake` *(planned)* | Pending protocol spec or Wireshark capture (details below). |

---

## 3. Lake Control Protocols: What Is Known vs. What Is Missing

Lab.gruppen PLM 20K44 does **not** support open standards like AES70 / OCA. It uses two proprietary UDP protocols:

### A. DLM — Direct Lake Messaging (UDP Port `6015`)
- **Format:** Structured text commands over UDP (`.` path hierarchy, `!` to write/execute, `?` to read — e.g. `Dev.Preset.Recall!1`).
- **Documentation:** Not published publicly online. The *Lake Controller Operation Manual* instructs integrators to request the **DLM Control Protocol Specification PDF** by emailing `support@lakeprocessing.com` (or via the Music Tribe / Lab.gruppen support portal).
- **Limitation:** Public documentation and Lab.gruppen's own Q-SYS (`.qplug`) and Crestron modules expose **gain, delay, mute, phase, limiters (VPL/MaxRMS/MaxPeak), input routing, preset recall, standby, and metering**, but historically **do not expose individual parametric EQ / Mesa EQ filter band editing** (creating/modifying frequency, gain, and Q/BW per band).

### B. Lake Controller Native Protocol (UDP Port `6004`)
- **Format:** Proprietary binary UDP protocol used by the Windows Lake Controller application for discovery, session sync, metering, and **live PEQ / Raised Cosine / Mesa EQ editing**.
- **Documentation:** Never published by Lab.gruppen/Dolby; no public open-source library or Bitfocus Companion module exists.

### C. Why Offline Save Files Cannot Replace a Live Capture
Lake Controller stores offline presets and system layouts in proprietary binary files (`.msm`, `.csm`, `.csc`, `.cbm`, `.mbm`) and supports plain-text `.fir` impulse imports.

- **What diffing save files *can* give you:** The on-disk binary structure of EQ parameters (potentially allowing offline export of a `.msm`/`.csm` preset file to load manually in Lake Controller).
- **What save files *cannot* give you:** The live UDP wire protocol — frame discovery, handshake/session state, frame/module addressing headers, sequence/ACK framing, checksums, and live parameter-update opcodes on UDP port `6004`.
- **Virtual Frames limitation:** Lake Controller's offline Virtual PLM 20K44 frames operate locally in memory and do not emit live hardware-sync UDP packets without a real frame answering discovery on the network.

---

## 4. Next Steps When Ready to Implement `crates/audai-lake`

### Step 1: Request Official DLM Documentation (No Hardware Needed)
Email `support@lakeprocessing.com` (or open a Music Tribe support ticket) requesting the latest **DLM Control Protocol Specification PDF** for PLM+ / PLM 20K44, and ask specifically whether current firmware supports PEQ or EQ overlay band control over DLM (`6015`).

### Step 2: Capture a Short Wireshark Trace Against a PLM 20K44
Next time you are connected to a PLM 20K44 with Lake Controller on Windows:

1. Start Wireshark on the Lake/Dante Ethernet NIC with capture filter:
   ```text
   udp portrange 6000-6020
   ```
2. Record **10 seconds of idle traffic** (establishes heartbeat/metering baseline).
3. Perform **one isolated action every ~3 seconds**, noting the amp IP, module letter (`A`–`D`), and exact values typed:
   - Add 1 PEQ band in a dedicated user EQ overlay (e.g. `100 Hz`, `0.0 dB`, `BW 1.0 oct`)
   - Change frequency: `100 Hz` → `200 Hz` → `500 Hz`
   - Change gain: `0.0 dB` → `-3.0 dB` → `-6.0 dB`
   - Change bandwidth / Q: `1.0 oct` → `0.5 oct` → `0.33 oct`
   - Bypass and unbypass that EQ overlay/band
   - Delete the band
4. Save the capture as `.pcapng`. From that single ~30-second trace we can map the exact framing, addressing, endianness, float/fixed-point encoding, and checksums.

### Step 3: Lake Filter Math Alignment (`audai-dsp`)
Before deploying live closed-loop fitting to a PLM 20K44, match the optimizer's transfer-function model in `crates/audai-dsp` to whichever Lake EQ block we target:
- **Lake Input / Module EQ (Mesa / Raised Cosine):** Defined in **octave bandwidth** rather than biquad $Q$, with zero adjacent-band bleed:
  $$\text{BW}_{\text{oct}} = \frac{2}{\ln 2} \sinh^{-1}\!\left(\frac{1}{2Q}\right)$$
- **Lake Output PEQ:** Uses **Orfanidis-compensated parametric biquads** to avoid high-frequency bandwidth warping near Nyquist.

### Step 4: 20 kW Amplifier Safety Rules (Mandatory in `crates/audai-lake`)
- **Scope restriction:** Only write to a single dedicated user EQ overlay/module — **never** send packets touching crossovers, VPL/LimiterMax, output gains, polarity, or input routing.
- **Disarmed by default:** Always boot in monitor-only mode until the operator clicks **Arm HW**.
- **Strict boost ceiling:** Keep `max_boost_db = 0.0` (cut-only) as the default guardrail inside `sanitize_chain_for_hardware`.
- **Rate limiting & rollback:** Enforce `min_update_interval_ms` (default `250 ms`), verify ACKs/echoes from the frame, and wire `Bypass` to immediately bypass the dedicated overlay on the amp.
