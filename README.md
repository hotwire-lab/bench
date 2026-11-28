# HotWire Bench — Mixed-Signal Scope, Logic Analyzer & Generator

**One browser instrument for analog, digital, protocol and stimulus work.**  
HotWire Bench V0.1 combines a 2-channel calibrated ADC scope, an 8-channel logic
analyzer, UART/SPI/I²C decoders and a hardware LEDC generator in a single
oscilloscope-style timebase. It runs on a **Seeed Studio XIAO ESP32-S3** over
Web Serial (desktop) or WebUSB (Android).

> This is the first integrated Bench release. The dedicated Logic / Scope /
> SDR / Serial / Gen apps remain available while the one-program workflow is
> validated.

![HotWire Bench mixed-signal capture](docs/bench.jpg)

## Features (V0.1)

- **Shared timebase:** every stream carries device-side `t0`, actual sample
  rate, trigger timestamp, trigger uncertainty, ADC channel skew and gap flags.
  Host arrival time is never used as signal time.
- **2 analog channels:** `D0` / `D1`, 12-bit ADC, 83.3 kSPS total (≈41.7 kSPS
  per channel), eFuse curve-fit calibration to mV.
- **8 digital channels:** `D0`–`D7`, 1 MSPS default, 32 k samples (32.8 ms),
  rising/falling/any-edge trigger and 0–75 % pre-trigger.
- **Generator:** LEDC square/PWM on `D6`, 1 kHz / 10 kHz / 100 kHz,
  25/50/75 % duty. The output is timestamped and appears on the D6 lane.
- **Decoders:** UART, SPI and I²C from the shared logic decoder core. UART is
  preconfigured for `D7` at 115200 baud; the demo mirrors its UART burst to D7.
- **Mixed-signal canvas:** auto-scaled analog lanes, digital step lanes,
  trigger marker, cursor readout, time ruler, decoder bubbles and touch
  pinch/pan. All lanes use the same time axis even with different sample rates.
- **No-wiring self-test:** D0=1 kHz, D1=2 kHz, D6=10 kHz and D7=UART `0x55`.
- **Demo + hardware capture:** an offline simulator, plus **LOAD HW CAPTURE**
  for a raw `0xB2` frame written by the test script.

## Hardware

| Function | Pins | Notes |
|---|---|---|
| Analog A0/A1 | `D0` / `D1` (GPIO1/2) | ADC1_CH0/1, 0–3.3 V only |
| Digital D0–D7 | GPIO1–6, 43, 44 | 1 MSPS default, up to 20 MSPS in the inherited LA engine |
| Generator | `D6` (GPIO43) | LEDC square/PWM; disable before using D6 as an external input |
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

## Hardware-in-the-loop test

The firmware self-test makes the full path testable without probes:

```powershell
python -m venv .venv
.venv\Scripts\python -m pip install pyserial
.venv\Scripts\python scripts\bench_test.py --port COM13 --repeats 10
```

It validates the `0xB2` frame, 1 MSPS digital rate, ADC rate, trigger index,
10 kHz on D6, 1 kHz on A0 and UART `0x55` on D7, then writes
`public/last_capture.bin`. Open the app, click **LOAD HW CAPTURE**, and the same
hardware frame is rendered in the browser. This also works when the browser
cannot open a native Web Serial port picker.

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

### Known V0.1 limits

- ADC channels are multiplexed: **skew ≈ 12 µs** at 83.3 kSPS total. This is
  reported per channel; it is not a simultaneous-sampling ADC.
- Analog trigger is not implemented yet; trigger is digital-edge only.
- `D0`/`D1` are primarily analog in this build. Their digital lanes may stay
  flat while the ADC owns those pins.
- Generator is square/PWM only (no DDS sine).
- 20 MSPS digital + analog simultaneously is out of scope; 1 MSPS is the
  tested mixed-signal default.
- SDR is not yet a source. The frame model leaves room for an RF envelope
  stream and timestamped I/Q snapshots in a later release.
- XIAO ESP32-C6 is not built in V0.1.

## Architecture

```text
ESP32-S3 firmware
  ├─ analog ADC DMA ring (D0/D1, 83.3 kSPS total)
  ├─ digital capture engine (1 MSPS, 32k, edge trigger)
  ├─ LEDC generator + self-test
  └─ 0xB2 frame: t0/rates/trigger + digital bytes + 2×u16 mV

Rust/WASM host
  ├─ hotwire-core transport/handshake (ToolId::Bench)
  ├─ 0xB2 codec + device timebase
  ├─ shared UART/SPI/I²C decoders
  └─ BenchCanvas: analog + digital + decoder lanes on one time axis
```

The app is a purpose-built fork of the Logic Analyzer shell for V0.1. Shared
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
