# HotWire Bench timing model

The Bench frame is designed so the browser never has to guess when a sample
happened. USB packet arrival time is only a transport detail; it is not used for
the signal axis.

## Device timestamps

| Field | Meaning |
|---|---|
| `digital_t0_us` | `esp_timer_get_time()` at the first digital sample (device epoch) |
| `adc_t0_us` | device time at the start of the transmitted analog window |
| `trigger_us` | device time at the trigger (ADC threshold crossing for AD triggers) |
| `trigger_index` | digital sample index at the trigger (backdated for AD triggers) |
| `adc_trigger_q16` | trigger position inside the analog vector, Q16.16 |
| `digital_rate_hz` | actual measured digital sample rate |
| `adc_total_rate_hz` | configured total ADC conversion rate |
| `adc_channel_rate_hz` | per-channel ADC rate (total / active AD channels) |
| `skew[ch]` | ADC channel slot skew in µs |

## Time conversion

```text
t_dig(n) = digital_t0_us + n · 1e6 / digital_rate_hz
t_adc(n) = adc_t0_us + n · 1e6 / adc_channel_rate_hz + skew[ch]
```

Trigger-relative display time is `t - trigger_us`. A digital sample at
`trigger_index` is at zero; an analog sample at `adc_trigger_q16 / 65536` is at
zero.

The canvas maps both streams through time, not through a shared sample index:

```text
x(t) = (t - view_start_us) / view_span_us · width
```

This is why 1 MSPS digital and 41.7 kSPS/ch analog stay aligned even though
their sample grids are different.

## Uncertainty

- **Digital trigger:** ±0.5 digital sample. At 1 MSPS this is ±0.5 µs.
- **Analog timing:** ±0.5 analog sample plus ADC noise and hysteresis. At
  41.7 kSPS/ch (2 AD channels) this is ±12 µs. Analog triggering adds up to one
  64-sample ADC DMA frame (~0.8 ms at 83.3 kSPS total) of detection latency.
- **Channel skew:** up to four ADC channels are converted sequentially. With
  N active AD channels the slot skew is approximately `1 / total ADC rate`
  (≈12 µs at 83.3 kSPS). The canvas draws each channel with its reported
  offset; the offset is also included in the frame.
- **Absolute time:** `esp_timer` is a device session clock, not UTC. Do not
  compare absolute timestamps across devices without a hardware sync pulse.
- **Gaps:** the device sets an overrun/abort flag if a DMA or capture gap
  occurs. The UI must not draw across a gap as if it were continuous data.

## Analog trigger

The ADC task compares each sample of the selected AD channel with the
configured threshold (`0–3300 mV`, command `0x35`). Rising, falling and any
crossings are supported. An 8 mV hysteresis band suppresses ADC noise around
the threshold.

The ADC trigger is armed only after the digital pre-trigger ring has been
filled. Crossings whose samples were taken before arming are ignored. The ADC
DMA frame is 64 samples, so a crossing is normally observed within ~0.8 ms at
the 83.3 kSPS total rate. Once the flag is seen, the digital capture loop stops
at its next sample; that sample is the digital trigger position.

The transmitted analog vector is a trigger-centred snapshot, capped at 3072
samples per channel. When the digital capture is longer, the analog trace
covers only this shorter span; `adc_t0_us` points to its first sample and
`adc_trigger_q16` to the trigger inside it. The digital and analog streams stay
aligned, but the analog trace is intentionally a window around the trigger
rather than the full digital capture. The digital trigger index is backdated
by the measured ADC detection lag, so the threshold crossing sits on the
trigger line within about one ADC sample.

For an AD trigger the digital trigger index is backdated by the measured ADC
detection lag, so the digital trigger sample and the analog threshold crossing
coincide. Free-run and timeout captures have no real trigger; their retained
analog window is placed using `adc_t0_us` / `trigger_us` instead of the analog
trigger index.

At high sample rates the trigger wait is bounded to 20 ms; at 50 kHz and below
the low-speed path allows up to 5 s. Timeout behavior is unchanged (`AUTO TRIG`).

The command format is `0x35, level_lo, level_hi, 0, 0`; the threshold is in mV.
The capture command (`0x20`) uses bit 2 of `p3` as the analog-trigger flag;
bits 0–1 select the edge and bits 4–5 the pre-trigger ratio.

## Output time

Each DO channel is a hardware LEDC square or a static level started by the
device command. Its readback is captured in the digital bit stream, so the
measured edge on that lane is the truth. For external equipment, use a
loopback/reference channel or a hardware sync pulse; do not treat the host
command time as the pin transition time.

## Frame `0xB2` (v2)

Payload is little-endian. V1 frames from the first Bench prototype are still
decoded with the legacy two-analog layout.

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | version = 2 |
| 1 | 1 | Bench flags |
| 2 | 4 | digital rate (Hz) |
| 6 | 4 | ADC total rate (Hz) |
| 10 | 4 | ADC per-channel rate (Hz) |
| 14 | 2 | digital sample count |
| 16 | 2 | analog sample count per active AD channel |
| 18 | 2 | digital trigger index |
| 20 | 8 | trigger_us |
| 28 | 8 | digital_t0_us |
| 36 | 8 | adc_t0_us |
| 44 | 4 | adc_trigger_q16 |
| 48 | 1 | analog mask (bits D0–D3) |
| 49 | 2 | mode mask, 2 bits per pin (0 off, 1 AD, 2 DI, 3 DO) |
| 51 | 1 | reserved |
| 52 | 4 | legacy generator frequency (0 in v2) |
| 56 | 2 | legacy generator duty |
| 58 | 8 | legacy generator start |
| 66 | N | digital samples, bit 0 = D0 … bit 7 = D7 |
| … | 2·M | analog channel for the lowest set analog-mask bit |
| … | 2·M | analog channel for the next set bit, in ascending pin order |
| end | 1 | XOR checksum over the whole frame |

Bench flags: bit 0 triggered, bit 1 auto, bit 2 ADC overrun, bit 3 outputs
active, bit 4 self-test, bit 5 ADC clip, bit 6 digital abort/gap.

Channel commands: `0x33` sets one pin (`pin, mode, output_code, duty`) and
`0x34` applies the pending eight-pin configuration atomically.

