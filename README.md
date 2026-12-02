# HotWire Bench — Mixed-Signal Scope, Logic Analyzer & Generator

**One browser instrument for analog, digital, protocol and stimulus work.**  
HotWire Bench V0.2 combines a calibrated ADC scope, an 8-channel logic
analyzer, UART/SPI/I²C decoders and per-pin digital outputs in a single
oscilloscope-style timebase. It runs on a **Seeed Studio XIAO ESP32-S3** over
Web Serial (desktop) or WebUSB (Android).

Each of the eight pins `D0`–`D7` can be **Off**, **AD** (D0–D3 only),
**DI** (digital input), or **DO** (digital output). All channels share one
draggable scope plot; digital traces are thin overlays without lane
backgrounds, so they can be placed on top of each other or over analog traces.
`D6` / `D7` are labelled and reserved for the future UART terminal
(`TX` / `RX`) but remain selectable as normal channels.

> This is the first integrated Bench release. The dedicated Logic / Scope /
> SDR / Serial / Gen apps remain available while the one-program workflow is
> validated.

![HotWire Bench mixed-signal capture](docs/bench.jpg)

## Features

- **Max 8 configurable channels:** each pin selects `Off / AD / DI / DO`.
  AD is available on `D0`–`D3`; DI and DO on all eight pins.
- **Shared timebase:** every stream carries device-side `t0`, actual sample
  rate, trigger timestamp, trigger uncertainty, ADC channel skew and gap flags.
  Host arrival time is never used as signal time.
- **Analog scope:** up to 4 AD channels, 12-bit ADC, 83.3 kSPS total
  (per-channel rate = total / active AD channels), eFuse calibration to mV.
- **Digital capture:** 1 MSPS default, 32 k samples (32.8 ms),
  rising/falling/any-edge trigger and 0–75 % pre-trigger.
- **Analog threshold trigger:** any AD channel (`D0`–`D3`) can trigger on a
  0–3300 mV level with rising, falling or any crossing. The threshold is set in
  the top bar; the ADC task detects the crossing and stops the same
  pre-triggered digital capture window. Requires firmware `0.3.2` or newer.
- **Per-pin digital output:** every DO pin can be Low, High, 1 kHz, 10 kHz or
  100 kHz square. Output readback is captured in the digital stream.
- **Scope-style channel movement:** all channels share one graticule. Drag any
  channel tag vertically to move it; digital traces have no lane background and
  can be overlapped freely with analog traces and each other.
- **Channel selection:** click a channel tag or bottom-bar chip to highlight
  that trace. The selected trace is drawn thicker with a soft glow and its tag
  gets a glowing outline; the other traces keep their normal brightness.
- **All-channel bottom bar:** every pin `D0`–`D7` is listed with mode and
  position, including Off channels. Clicking a chip selects the channel and
  opens its mode, output, scale and position controls. Analog chips show the
  effective scale (`~5.0 V/div` = auto). The strip scrolls to the selected
  channel, and the detail row stays one line tall on narrow screens.
- **Per-channel vertical controls:** analog channels have Auto or manual
  V/div (100 mV–5 V) and a ground position in divisions. Digital channels have
  position plus a height scale (0.5×–3×). Drag any tag to move the channel; roll
  the wheel over a tag to change its scale (V/div for AD, height for DI/DO).
  The selected channel's POS buttons and reset sit in the bottom bar. Position
  is kept when the channel mode changes; analog V/div returns to Auto.
- **Saved view settings:** per-channel position, manual V/div and digital height
  are stored in browser `localStorage` (`hotwire.channelViews.v1`) and restored
  on reload.
- **Decoders:** UART, SPI and I²C from the shared logic decoder core. UART is
  preconfigured for `D7` at 115200 baud; decoded frames are drawn directly on
  the canvas.
- **UART-terminal aware pinout:** `D6` is marked `UART TX`, `D7` is marked
  `UART RX`, and both remain part of the eight-channel list.
- **No-wiring self-test:** D0=1 kHz, D1=2 kHz, D6=10 kHz and D7=UART `0x55`.
- **Demo + hardware capture:** an offline simulator, plus **LOAD HW CAPTURE**
  for a raw `0xB2` v2 frame written by the test script.

## Hardware

| Function | Pins | Notes |
|---|---|---|
| AD inputs | `D0`–`D3` (GPIO1–4) | ADC1_CH0–3, 0–3.3 V only |
| Digital input | `D0`–`D7` | 1 MSPS default, 32 k samples |
| Digital output | `D0`–`D7` | Low / High / 1 kHz / 10 kHz / 100 kHz square |
| UART terminal (future) | `D6` TX · `D7` RX | Marked in the channel list; still usable as normal channels |
| UART self-test | `D7` (GPIO44) | UART1 TX, 115200 8N1, byte `0x55` every 1 ms |

> **Electrical limits:** 3.3 V CMOS only. Never apply negative voltages or more
> than 3.3 V to an ADC pin. Use a 10:1 probe/divider and a common ground.

## Build & Flash (COM13)

Tested with Arduino ESP32 core `3.3.11`, `esptool` 5.3.1 and XIAO ESP32-S3
(8 MB PSRAM, 240 MHz).

```powershell
$AC = 'C:\Users\Kari\AppData\Local\Programs\Arduino IDE\resources\app\lib\backend\resources\arduino-cli.exe'
$FQBN = 'esp32:esp32:XIAO_ESP32S3:USBMode=hwcdc,CDCOnBoot=default,PSRAM=opi'

& $AC compile --fqbn $FQBN bench/firmware/HotWire_Bench_XIAO_ESP32S3
& $AC upload -p COM13 --fqbn $FQBN bench/firmware/HotWire_Bench_XIAO_ESP32S3
```

The web app:

```powershell
cd bench
trunk serve --port 8085
# or: trunk build --release
```

Bundled firmware for the in-app Web Flasher is in `public/firmware/`.
Current firmware is `0.3.2-bench`; the ADC timebase uses the configured
83.3 kSPS total, and the ADC DMA tail is drained before extraction so analog
and digital channels stay aligned. The ADC ring has 8192 entries per channel,
which keeps the 1-AD path safe with the 30 ms DMA drain.

## Hardware-in-the-loop test

The firmware self-test makes the full path testable without probes:

```powershell
python -m venv .venv
.venv\Scripts\python -m pip install pyserial
.venv\Scripts\python scripts\bench_test.py --port COM13 --repeats 10
```

It validates the `0xB2` v2 frame, 1 MSPS digital rate, ADC rate, trigger index,
10 kHz on D6, 1 kHz on A0 and UART `0x55` on D7, then writes
`public/last_capture.bin`. Open the app, click **LOAD HW CAPTURE**, and the same
hardware frame is rendered in the browser. This also works when the browser
cannot open a native Web Serial port picker.

Channel-role combinations:

```powershell
.venv\Scripts\python scripts\bench_modes_test.py --port COM13
```

This checks all-DI, four-AD + four-DI and per-pin DO output/readback, then
restores the default `D0/D1 = AD`, `D2–D7 = DI` layout.

Trigger paths:

```powershell
.venv\Scripts\python scripts\bench_trigger_test.py --port COM13
```

This sweeps rising/falling/any edge with all four pre-trigger ratios, checks
free run, verifies DO-pin triggering, and confirms that constant sources
produce the expected `AUTO` timeout.

Analog-threshold trigger check:

```powershell
.venv\Scripts\python scripts\bench_analog_trigger_test.py --port COM13
```

This tests D0/D1 AD threshold triggering, rising/falling/any crossings, all
pre-trigger ratios, low-speed capture, an above-signal level (`AUTO` timeout),
the D5→D0 loopback, and that the D5 edge and AD crossing stay within about one
ADC DMA frame of the trigger position.

D5 → D0 loopback check (requires a jumper from D5 to D0):

```powershell
.venv\Scripts\python scripts\bench_d5_d0_test.py --port COM13
```

This drives D5 as a 1 kHz DO, triggers on D5, and checks that D0's ADC sees
the same 1 kHz signal with the correct timebase.

The 1-AD path has its own self-test check:

```powershell
.venv\Scripts\python scripts\bench_one_ad_test.py --port COM13
.venv\Scripts\python scripts\bench_one_ad_test.py --port COM13 --ad-pin 1
```

This verifies the 8192-entry ADC ring, the 1-AD timebase and a 1 kHz D0
(or 2 kHz D1) capture with a 10 kHz D6 trigger.

### Restore the Logic Analyzer firmware

The Bench image replaces the stock Logic Analyzer firmware on the same XIAO.
To restore the bundled LA 1.2.1 image:

```powershell
$ESP = 'C:\Users\Kari\AppData\Local\Arduino15\packages\esp32\tools\esptool_py\5.3.1\esptool.exe'
& $ESP --chip esp32s3 --port COM13 write_flash -z `
  0x0 logic-analyzer/public/firmware/HotWire_XIAO_ESP32S3.ino.bootloader.bin `
  0x8000 logic-analyzer/public/firmware/HotWire_XIAO_ESP32S3.ino.partitions.bin `
  0xe000 logic-analyzer/public/firmware/boot_app0.bin `
  0x10000 logic-analyzer/public/firmware/HotWire_XIAO_ESP32S3.ino.bin
```

## Timebase model

```text
t_dig(n) = digital_t0_us + n · 1e6 / digital_rate_hz
t_adc(n) = adc_t0_us + n · 1e6 / adc_channel_rate_hz + skew[ch]
trigger  = digital_t0_us + trigger_index · 1e6 / digital_rate_hz
```

The canvas converts every stream to time before drawing. It never draws analog
and digital by sample index. See [`docs/timing.md`](docs/timing.md) for the
metadata layout, uncertainty and limitations.

### Known limits

- ADC channels are multiplexed: **slot skew ≈ 1 / total ADC rate** (≈12 µs at
  83.3 kSPS total). With four AD channels, first-to-last skew is ≈36 µs. This
  is reported per channel; it is not a simultaneous-sampling ADC.
- Trigger source can be `AD` (level threshold), `DI` or `DO`. `Off` pins are
  excluded from the trigger selector. Analog triggering requires firmware
  `0.3.2` or newer.
- Analog trigger detection granularity is one 64-sample ADC DMA frame
  (~0.8 ms at 83.3 kSPS total), which bounds trigger latency. The digital
  trigger index is backdated to the measured crossing, so the crossing sits on
  the trigger line within about one ADC sample; this is still a level
  comparator, not a precision timing instrument.
- The transmitted analog window is capped at 3072 samples per channel and is
  centred on the trigger. At slow digital timebases the AD trace therefore
  covers a shorter span than the digital trace; the canvas badge shows the
  actual `ADC win` duration.
- At 100 kHz and above, the high-speed capture path waits at most 20 ms for
  an edge. For slow signals use 50 kHz or lower; a timed-out capture is marked
  `AUTO TRIG` on the canvas.
- Applying a channel configuration disables the firmware self-test. The UI
  clears the SELF-TEST button at the same time.
- A pin in `AD` mode is owned by the ADC, so its digital lane is not shown.
  Use `DI`/`DO` when the digital readback is required.
- Outputs are square/PWM only (no DDS sine).
- 20 MSPS digital + analog simultaneously is out of scope; 1 MSPS is the
  tested mixed-signal default.
- UART terminal is not implemented yet; `D6`/`D7` are labelled and reserved
  but currently behave as normal channels.
- SDR is not yet a source. The frame model leaves room for an RF envelope
  stream and timestamped I/Q snapshots in a later release.
- XIAO ESP32-C6 is not built in V0.2.

## Architecture

```text
ESP32-S3 firmware
  ├─ configurable ADC DMA ring (D0–D3, 83.3 kSPS total)
  ├─ digital capture engine (1 MSPS, 32k, digital/analog threshold trigger)
  ├─ per-pin DO generator + self-test
  └─ 0xB2 v2 frame: t0/rates/trigger + mode/analog masks +
     8 digital bits + N×u16 mV

Rust/WASM host
  ├─ hotwire-core transport/handshake (ToolId::Bench)
  ├─ 0xB2 codec + device timebase
  ├─ shared UART/SPI/I²C decoders
  └─ BenchCanvas: draggable analog/digital tracks on one time axis
```

The app is a purpose-built fork of the Logic Analyzer shell for V0.2. Shared
timebase and decoder code will move back into `hotwire-core` as the Bench
interface stabilises.

## Verification

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
cargo clippy --target wasm32-unknown-unknown -- -D warnings
trunk build --release
python scripts/verify_firmware.py
python scripts/bench_test.py --port COM13 --repeats 10
```

## License

Copyright © 2026 Kari Vierimaa, Kempele — Apache License 2.0.
