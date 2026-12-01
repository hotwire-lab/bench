#!/usr/bin/env python3
"""Verify D5 DO -> D0 AD wiring and D5-based triggering."""

from __future__ import annotations

import argparse
import sys
import time

import serial

from bench_test import channel_bits, command, edge_indices, parse_bench, read_frame

DEFAULT = [(0, 1), (1, 1), (2, 2), (3, 2), (4, 2), (5, 2), (6, 2), (7, 2)]


def configure(port: serial.Serial, modes, outputs=None):
    outputs = outputs or {}
    for pin in range(8):
        mode = dict(modes).get(pin, 2)
        out = outputs.get(pin, 0)
        port.write(command(0x33, pin, mode, out, 50))
    port.write(command(0x34))
    time.sleep(0.45)


def capture(port: serial.Serial) -> dict:
    port.write(command(0x20, 6, 5, 0x21, 32))  # 1 MHz, D5 rising, 50% pre, 32k
    frame = read_frame(port)
    if frame is None:
        raise RuntimeError("no Bench capture frame")
    return parse_bench(frame)


def frequency(bits: list[int], rate: float) -> float:
    edges = edge_indices(bits)
    if len(edges) < 4:
        return 0.0
    half = (edges[-1] - edges[0]) / (len(edges) - 1)
    return rate / (2.0 * half) if half else 0.0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", default="COM13")
    ap.add_argument("--one-ad", action="store_true", help="capture D0 only (tests ADC ring headroom)")
    args = ap.parse_args()
    failures: list[str] = []
    port = serial.Serial(args.port, 115200, timeout=0.2)
    time.sleep(0.4)
    port.reset_input_buffer()

    try:
        port.write(command(0x32, 0))  # self-test off
        modes = [(0, 1), (1, 1), (2, 2), (3, 2), (4, 2), (5, 3), (6, 2), (7, 2)]
        if args.one_ad:
            modes = [(0, 1), (5, 3)] + [(pin, 2) for pin in range(1, 8) if pin != 5]
        configure(port, modes, {5: 2})  # D5 = 1 kHz square
        data = capture(port)
        print(
            f"flags=0x{data['flags']:02x} trig={data['trig_index']} "
            f"DIG={data['dig_rate']} ADC={data['adc_ch']}/ch"
        )
        if not (data["flags"] & 0x01):
            failures.append("trigger not found")
        if data["flags"] & 0x02:
            failures.append("auto trigger timeout")
        if data["trig_index"] != 16384:
            failures.append(f"trigger index {data['trig_index']} != 16384")

        d5 = channel_bits(data["digital"], 5)
        f5 = frequency(d5, data["dig_rate"])
        if abs(f5 - 1000.0) > 20.0:
            failures.append(f"D5 frequency {f5:.1f} Hz")

        a0 = data["analog0"]
        if not a0:
            failures.append("no D0 analog data")
        else:
            lo, hi = min(a0), max(a0)
            a0_bits = [1 if value > 1650 else 0 for value in a0]
            f0 = frequency(a0_bits, data["adc_ch"])
            a0_edges = edge_indices(a0_bits)
            intervals = [
                a0_edges[i + 1] - a0_edges[i]
                for i in range(len(a0_edges) - 1)
            ]
            if intervals:
                ordered = sorted(intervals)
                print(
                    "D0 edge intervals: "
                    f"n={len(ordered)} min={ordered[0]} "
                    f"median={ordered[len(ordered) // 2]} max={ordered[-1]}"
                )
            print(f"D0 analog swing={lo}..{hi} mV, edges={f0:.1f} Hz, samples={len(a0)}")
            if hi - lo < 2500:
                failures.append(f"D0 analog swing {lo}..{hi} mV")
            if abs(f0 - 1000.0) > 40.0:
                failures.append(f"D0 analog frequency {f0:.1f} Hz")
        print(f"D5 frequency={f5:.1f} Hz")
    finally:
        port.write(command(0x32, 0))
        configure(port, DEFAULT)
        port.close()

    if failures:
        print("FAIL:", file=sys.stderr)
        for failure in failures:
            print(f"  - {failure}", file=sys.stderr)
        return 1
    print("PASS: D5 -> D0 wiring, D5 trigger, D0 ADC")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
