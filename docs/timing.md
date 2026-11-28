# HotWire Bench timing model

The Bench frame is designed so the browser never has to guess when a sample
happened. USB packet arrival time is only a transport detail; it is not used for
the signal axis.

## Device timestamps

| Field | Meaning |
|---|---|
| `digital_t0_us` | `esp_timer_get_time()` at the first digital sample (device epoch) |
| `adc_t0_us` | device time at the start of the analog capture window |
| `trigger_us` | device time at the digital trigger edge |
| `trigger_index` | digital sample index at the trigger |
| `adc_trigger_q16` | trigger position inside the analog vector, Q16.16 |
| `digital_rate_hz` | actual measured digital sample rate |
| `adc_total_rate_hz` | actual measured total ADC conversion rate |
| `adc_channel_rate_hz` | actual per-channel ADC rate (total / 2) |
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
  41.7 kSPS/ch this is ±12 µs.
- **Channel skew:** the two ADC channels are converted sequentially. At
  83.3 kSPS total, channel 1 is approximately 12 µs after channel 0. The
  canvas draws channel 1 with this offset; it is also reported in the frame.
- **Absolute time:** `esp_timer` is a device session clock, not UTC. Do not
  compare absolute timestamps across devices without a hardware sync pulse.
- **Gaps:** the device sets an overrun/abort flag if a DMA or capture gap
  occurs. The UI must not draw across a gap as if it were continuous data.

## Why the analog trigger is not in V0.1

The analog path is sampled at 41.7 kSPS/ch, so a software edge trigger has
roughly ±12 µs resolution. V0.1 therefore uses the 1 MSPS digital edge as the
trigger source and extracts the analog window around the same device timestamp.
Analog edge/window/pulse triggers are a planned extension.

## Generator time

`gen_start_us` records when the LEDC generator was started. The generated
square wave is also visible on the captured `D6` lane, so the measured edge is
the truth. For external equipment, use a loopback/reference channel or a
hardware sync pulse; do not treat the host command time as the pin transition
time.

## Frame `0xB2`

Payload is little-endian:

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | version = 1 |
| 1 | 1 | Bench flags |
| 2 | 4 | digital rate (Hz) |
| 6 | 4 | ADC total rate (Hz) |
| 10 | 4 | ADC per-channel rate (Hz) |
| 14 | 2 | digital sample count |
| 16 | 2 | analog sample count per channel |
| 18 | 2 | digital trigger index |
| 20 | 8 | trigger_us |
| 28 | 8 | digital_t0_us |
| 36 | 8 | adc_t0_us |
| 44 | 4 | adc_trigger_q16 |
| 48 | 4 | generator frequency (Hz) |
| 52 | 2 | generator duty (%) |
| 54 | 8 | generator start (µs) |
| 62 | 2 | ADC channel 0 skew (µs) |
| 64 | 2 | ADC channel 1 skew (µs) |
| 66 | N | digital samples, bit 0 = D0 … bit 7 = D7 |
| … | 2·M | analog channel 0, u16 mV |
| … | 2·M | analog channel 1, u16 mV |
| end | 1 | XOR checksum over the whole frame |

Bench flags: bit 0 triggered, bit 1 auto, bit 2 ADC overrun, bit 3 generator
on, bit 4 self-test, bit 5 ADC clip, bit 6 digital abort/gap.
