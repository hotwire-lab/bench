#!/usr/bin/env python3
"""Verify the 1-AD-channel path and ADC ring headroom with the self-test."""

from __future__ import annotations

import argparse
import sys
import time

import serial

from bench_test import channel_bits, command, edge_indices, parse_bench, read_frame

DEFAULT = [(0, 1), (1, 1), (2, 2), (3, 2), (4, 2), (5, 2), (6, 2), (7, 2)]


def configure(port: serial.Serial, modes):
    for pin in range(8):
        mode = dict(modes).get(pin, 2)
        port.write(command(0x33, pin, mode, 0, 50))
    port.write(command(0x34))
    time.sleep(0.45)


def frequency(bits: list[int], rate: float) -> float:
    edges = edge_indices(bits)
    if len(edges) < 4:
        return 0.0
    half = (edges[-1] - edges[0]) / (len(edges) - 1)
    return rate / (2.0 * half) if half else 0.0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", default="COM13")
    ap.add_argument("--ad-pin", type=int, choices=(0, 1), default=0)
    args = ap.parse_args()
    expected_hz = 1000.0 if args.ad_pin == 0 else 2000.0
    failures: list[str] = []
    port = serial.Serial(args.port, 115200, timeout=0.2)
    time.sleep(0.4)
    port.reset_input_buffer()

    try:
        # Configure before enabling self-test: applying channels disables it.
        configure(
            port,
            [(args.ad_pin, 1)] + [(pin, 2) for pin in range(8) if pin != args.ad_pin],
        )
        port.write(command(0x32, 1))  # self-test on
        time.sleep(0.25)

        port.write(command(0x20, 6, 6, 0x21, 32))  # 1 MSPS, D6 rising, 50%, 32k
        frame = read_frame(port)
        if frame is None:
            raise RuntimeError("no Bench capture frame")
        data = parse_bench(frame)
        print(
            f"flags=0x{data['flags']:02x} trig={data['trig_index']} "
            f"ADC={data['adc_ch']}/ch mask=0x{data['analog_mask']:02x} "
            f"samples={data['adc_count']}"
        )
        if not (data["flags"] & 0x01):
            failures.append("trigger not found")
        if data["flags"] & 0x02:
            failures.append("auto trigger timeout")
        if data["trig_index"] != 16384:
            failures.append(f"trigger index {data['trig_index']} != 16384")
        expected_mask = 1 << args.ad_pin
        if data["analog_mask"] != expected_mask:
            failures.append(
                f"analog mask 0x{data['analog_mask']:02x}, expected 0x{expected_mask:02x}"
            )
        if not (2650 <= data["adc_count"] <= 2800):
            failures.append(
                f"unexpected analog capture length {data['adc_count']} "
                "(expected about one 32k digital window)"
            )

        analog = data["analog"].get(args.ad_pin, [])
        if not analog:
            failures.append(f"no D{args.ad_pin} analog data")
        else:
            lo, hi = min(analog), max(analog)
            f0 = frequency(
                [1 if value > 1650 else 0 for value in analog],
                data["adc_ch"],
            )
            print(
                f"D{args.ad_pin} swing={lo}..{hi} mV, frequency={f0:.1f} Hz "
                f"(expected {expected_hz:.0f} Hz)"
            )
            if hi - lo < 2500:
                failures.append(f"D{args.ad_pin} swing {lo}..{hi} mV")
            if abs(f0 - expected_hz) > expected_hz * 0.05:
                failures.append(f"D{args.ad_pin} frequency {f0:.1f} Hz")

        d6 = channel_bits(data["digital"], 6)
        f6 = frequency(d6, data["dig_rate"])
        print(f"D6 frequency={f6:.1f} Hz")
        if not (9_500.0 <= f6 <= 10_500.0):
            failures.append(f"D6 frequency {f6:.1f} Hz")
    finally:
        port.write(command(0x32, 0))
        configure(port, DEFAULT)
        port.close()

    if failures:
        print("FAIL:", file=sys.stderr)
        for failure in failures:
            print(f"  - {failure}", file=sys.stderr)
        return 1
    print("PASS: 1-AD ADC ring/timebase")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
