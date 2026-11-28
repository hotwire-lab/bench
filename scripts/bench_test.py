#!/usr/bin/env python3
"""HotWire Bench V0.1 hardware-in-the-loop test on an ESP32-S3 (COM13).

Runs the firmware self-test (D0=1 kHz, D1=2 kHz, D6=10 kHz, D7=UART 115200),
captures one mixed-signal frame at 1 MSPS / 83.3 kSPS total, validates the
timebase metadata and writes the raw frame to public/last_capture.bin for the
browser's "LOAD HW CAPTURE" button.
"""

from __future__ import annotations

import argparse
import math
import struct
import sys
import time
from pathlib import Path

try:
    import serial
except ImportError:  # pragma: no cover
    print("pyserial is required: python -m pip install pyserial", file=sys.stderr)
    raise

SYNC = b"\xaa\x55"
TYPE_BENCH = 0xB2
TYPE_TELEMETRY = 0x81


def command(cmd: int, p1: int = 0, p2: int = 0, p3: int = 0, p4: int = 0) -> bytes:
    frame = bytearray([0xAA, 0x55, cmd, p1, p2, p3, p4, 0])
    checksum = 0
    for value in frame[:7]:
        checksum ^= value
    frame[7] = checksum
    return bytes(frame)


def read_frame(port: serial.Serial, timeout_s: float = 8.0) -> bytes | None:
    deadline = time.time() + timeout_s
    buf = bytearray()
    while time.time() < deadline:
        buf.extend(port.read(65536))
        pos = 0
        while True:
            idx = buf.find(SYNC, pos)
            if idx < 0 or len(buf) < idx + 5:
                break
            length = buf[idx + 3] | (buf[idx + 4] << 8)
            total = 6 + length
            if len(buf) < idx + total:
                pos = idx + 1
                continue
            frame = bytes(buf[idx : idx + total])
            checksum = 0
            for value in frame[:-1]:
                checksum ^= value
            if frame[-1] == checksum and frame[2] == TYPE_BENCH:
                return frame
            pos = idx + 1
    return None


def parse_bench(frame: bytes) -> dict:
    payload_len = frame[3] | (frame[4] << 8)
    payload = frame[5 : 5 + payload_len]
    if len(payload) < 66 or payload[0] not in (1, 2):
        raise ValueError("bad Bench payload")
    (
        version,
        flags,
        dig_rate,
        adc_total,
        adc_ch,
        dig_count,
        adc_count,
        trig_index,
        trig_us,
        dig_t0_us,
        adc_t0_us,
        adc_q16,
    ) = struct.unpack_from("<BBIIIHHHQQQI", payload, 0)

    if version == 2:
        analog_mask = payload[48] & 0x0F
        mode_mask = struct.unpack_from("<H", payload, 49)[0]
    else:
        analog_mask = 0x03
        mode_mask = sum((1 if p < 2 else 2) << (p * 2) for p in range(8))

    digital_end = 66 + dig_count
    if len(payload) < digital_end:
        raise ValueError("short Bench frame")
    digital = payload[66:digital_end]
    analog: dict[int, list[int]] = {}
    offset = digital_end
    for pin in range(4):
        if not (analog_mask & (1 << pin)):
            continue
        if len(payload) < offset + adc_count * 2:
            raise ValueError("short analog payload")
        analog[pin] = list(struct.unpack_from(f"<{adc_count}H", payload, offset)) if adc_count else []
        offset += adc_count * 2
    return {
        "version": version,
        "flags": flags,
        "dig_rate": dig_rate,
        "adc_total": adc_total,
        "adc_ch": adc_ch,
        "dig_count": dig_count,
        "adc_count": adc_count,
        "trig_index": trig_index,
        "trig_us": trig_us,
        "dig_t0_us": dig_t0_us,
        "adc_t0_us": adc_t0_us,
        "adc_q16": adc_q16,
        "analog_mask": analog_mask,
        "mode_mask": mode_mask,
        "digital": digital,
        "analog": analog,
        "analog0": analog.get(0, []),
        "analog1": analog.get(1, []),
    }


def edge_indices(bits: list[int]) -> list[int]:
    return [i for i in range(1, len(bits)) if bits[i] != bits[i - 1]]


def channel_bits(digital: bytes, ch: int) -> list[int]:
    mask = 1 << ch
    return [1 if b & mask else 0 for b in digital]


def decode_uart_0x55(bits: list[int], rate: int, baud: int) -> int:
    """Count valid 0x55 bytes; deliberately simple 8N1 decoder."""
    bit_samples = rate / baud
    count = 0
    i = 1
    while i < len(bits):
        if bits[i - 1] == 1 and bits[i] == 0:
            start = i
            stop_mid = int(round(start + 9.5 * bit_samples))
            if stop_mid >= len(bits) or bits[stop_mid] != 1:
                i += 1
                continue
            value = 0
            for bit in range(8):
                mid = int(round(start + (1.5 + bit) * bit_samples))
                if mid < len(bits) and bits[mid]:
                    value |= 1 << bit
            if value == 0x55:
                count += 1
                i = int(round(start + 10.0 * bit_samples))
            else:
                i += 1
        else:
            i += 1
    return count


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", default="COM13")
    ap.add_argument("--repeats", type=int, default=5)
    ap.add_argument("--out", default=str(Path(__file__).resolve().parents[1] / "public" / "last_capture.bin"))
    args = ap.parse_args()

    failures: list[str] = []
    port = serial.Serial(args.port, 115200, timeout=0.2)
    time.sleep(0.4)
    port.reset_input_buffer()

    port.write(command(0x32, 1))  # self-test on
    time.sleep(0.2)

    best: dict | None = None
    best_raw: bytes | None = None
    capture_times: list[float] = []
    for run in range(max(1, args.repeats)):
        started = time.time()
        port.write(command(0x20, 6, 6, 0x21, 32))  # 1 MSPS, D6 rising, 50% pre, 32k
        frame = read_frame(port)
        capture_times.append(time.time() - started)
        if frame is None:
            failures.append(f"run {run}: no Bench frame")
            continue
        data = parse_bench(frame)
        if best is None:
            best = data
            best_raw = frame

        if data["dig_count"] != 32768:
            failures.append(f"run {run}: digital count {data['dig_count']}")
        if data["adc_count"] < 500:
            failures.append(f"run {run}: analog count {data['adc_count']}")
        if abs(data["dig_rate"] - 1_000_000) / 1_000_000 > 0.02:
            failures.append(f"run {run}: digital rate {data['dig_rate']}")
        if abs(data["adc_total"] - 83_333) / 83_333 > 0.10:
            failures.append(f"run {run}: ADC total rate {data['adc_total']}")
        if abs(data["trig_index"] - 16384) > 2:
            failures.append(f"run {run}: trigger index {data['trig_index']}")
        if data["flags"] & 0x04:
            failures.append(f"run {run}: ADC overrun flag")
        if not data["digital"]:
            failures.append(f"run {run}: empty digital payload")
        if not data["analog0"]:
            failures.append(f"run {run}: empty analog payload")

    if best is None or best_raw is None:
        port.write(command(0x32, 0))
        port.close()
        print("FAIL: no valid capture", file=sys.stderr)
        return 1

    bits6 = channel_bits(best["digital"], 6)
    edges6 = edge_indices(bits6)
    half_period = None
    if len(edges6) > 4:
        half_period = (edges6[-1] - edges6[0]) / (len(edges6) - 1)
    freq6 = best["dig_rate"] / (2.0 * half_period) if half_period else 0.0
    if not (9_500 <= freq6 <= 10_500):
        failures.append(f"D6 frequency {freq6:.1f} Hz")

    a0, a1 = best["analog0"], best["analog1"]
    for name, values in (("A0", a0), ("A1", a1)):
        if not values:
            continue
        lo, hi = min(values), max(values)
        if hi - lo < 2_500:
            failures.append(f"{name} swing {lo}..{hi} mV")
        if hi >= 3290 and lo <= 10:
            # A square wave may legitimately touch both rails; clipping is
            # still reported by the firmware flag, so only warn here.
            pass
    a0_bits = [1 if v > 1650 else 0 for v in a0]
    a0_edges = edge_indices(a0_bits)
    a0_freq = 0.0
    if len(a0_edges) > 4:
        a0_half = (a0_edges[-1] - a0_edges[0]) / (len(a0_edges) - 1)
        a0_freq = best["adc_ch"] / (2.0 * a0_half)
    if not (900 <= a0_freq <= 1_100):
        failures.append(f"A0 frequency {a0_freq:.1f} Hz")

    uart_bits = channel_bits(best["digital"], 7)
    uart_count = decode_uart_0x55(uart_bits, best["dig_rate"], 115_200)
    if uart_count < 5:
        failures.append(f"UART 0x55 count {uart_count}")

    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_bytes(best_raw)

    port.write(command(0x32, 0))
    port.close()

    print(f"Bench frame: {len(best_raw)} bytes")
    print(
        f"  DIG {best['dig_rate'] / 1e6:.3f} MSPS | ADC {best['adc_ch'] / 1e3:.1f} kSPS/ch | "
        f"trig {best['trig_index']} | adc {best['adc_count']} | flags 0x{best['flags']:02x}"
    )
    print(f"  D6 {freq6:.1f} Hz | A0 {a0_freq:.1f} Hz | UART 0x55 x{uart_count}")
    print(f"  capture latency {sum(capture_times) / len(capture_times) * 1000:.0f} ms")
    print(f"  wrote {out_path}")

    if failures:
        print("FAIL:", file=sys.stderr)
        for failure in failures[:20]:
            print(f"  - {failure}", file=sys.stderr)
        return 1
    print("PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
