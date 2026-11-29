#!/usr/bin/env python3
"""Exercise HotWire Bench V0.2 channel-role combinations on COM13.

Cases:
  * all eight pins as DI: analog mask 0, no ADC payload
  * D0-D3 AD + D4-D7 DI: four analog vectors at total-rate / 4
  * D4 DO 1 kHz + D5 DO 10 kHz: readback edges on the digital stream
The firmware is restored to the default 2 AD + 6 DI layout afterwards.
"""

from __future__ import annotations

import argparse
import sys
import time

import serial

from bench_test import channel_bits, command, edge_indices, parse_bench, read_frame

DEFAULT = [(0, 1), (1, 1), (2, 2), (3, 2), (4, 2), (5, 2), (6, 2), (7, 2)]


def configure(port: serial.Serial, modes: list[tuple[int, int]], outputs: dict[int, int] | None = None):
    outputs = outputs or {}
    for pin in range(8):
        mode = dict(modes).get(pin, 2)
        out = outputs.get(pin, 0)
        port.write(command(0x33, pin, mode, out, 50))
    port.write(command(0x34))
    time.sleep(0.45)


def capture(port: serial.Serial) -> dict:
    port.write(command(0x20, 6, 0xFF, 0x21, 32))  # 1 MHz, free run, 32k
    frame = read_frame(port)
    if frame is None:
        raise RuntimeError("no capture frame")
    return parse_bench(frame)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", default="COM13")
    args = ap.parse_args()
    failures: list[str] = []
    port = serial.Serial(args.port, 115200, timeout=0.2)
    time.sleep(0.4)
    port.reset_input_buffer()
    port.write(command(0x32, 0))  # self-test off

    try:
        configure(port, [(pin, 2) for pin in range(8)])
        data = capture(port)
        if data["analog_mask"] != 0 or data["adc_count"] != 0:
            failures.append("all-DI still produced analog payload")
        if len(data["digital"]) != 32768:
            failures.append("all-DI digital depth")

        configure(port, [(0, 1), (1, 1), (2, 1), (3, 1), (4, 2), (5, 2), (6, 2), (7, 2)])
        data = capture(port)
        if data["analog_mask"] != 0x0F:
            failures.append(f"4AD analog mask {data['analog_mask']}")
        if sorted(data["analog"].keys()) != [0, 1, 2, 3]:
            failures.append(f"4AD pins {sorted(data['analog'])}")
        if data["adc_count"] < 400:
            failures.append(f"4AD sample count {data['adc_count']}")
        expected = data["adc_total"] / 4
        if data["adc_ch"] and abs(data["adc_ch"] - expected) > expected * 0.03:
            failures.append(f"4AD per-channel rate {data['adc_ch']} vs {expected:.0f}")

        configure(
            port,
            [(0, 2), (1, 2), (2, 2), (3, 2), (4, 3), (5, 3), (6, 2), (7, 2)],
            outputs={4: 2, 5: 3},  # D4 1 kHz, D5 10 kHz
        )
        data = capture(port)
        for pin, expected_hz in ((4, 1000.0), (5, 10000.0)):
            bits = channel_bits(data["digital"], pin)
            edges = edge_indices(bits)
            if len(edges) < 10:
                failures.append(f"D{pin} DO has few edges")
                continue
            half = (edges[-1] - edges[0]) / (len(edges) - 1)
            hz = data["dig_rate"] / (2.0 * half) if half else 0.0
            if abs(hz - expected_hz) > expected_hz * 0.02:
                failures.append(f"D{pin} DO {hz:.1f} Hz, expected {expected_hz:.0f}")
    finally:
        configure(port, DEFAULT)
        port.close()

    if failures:
        print("FAIL:", file=sys.stderr)
        for failure in failures:
            print(f"  - {failure}", file=sys.stderr)
        return 1
    print("PASS: DI / 4×AD / DO role combinations")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
