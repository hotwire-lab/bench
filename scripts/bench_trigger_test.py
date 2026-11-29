#!/usr/bin/env python3
"""Diagnose Bench trigger behavior against the connected XIAO ESP32-S3."""

from __future__ import annotations

import argparse
import sys
import time

import serial

from bench_test import channel_bits, command, parse_bench, read_frame

DEFAULT = [(0, 1), (1, 1), (2, 2), (3, 2), (4, 2), (5, 2), (6, 2), (7, 2)]
PRE_LABELS = {0: "0%", 1: "25%", 2: "50%", 3: "75%"}
EDGE_LABELS = {0: "falling", 1: "rising", 2: "any"}


def configure(port: serial.Serial, modes, outputs=None):
    outputs = outputs or {}
    for pin in range(8):
        mode = dict(modes).get(pin, 2)
        out = outputs.get(pin, 0)
        port.write(command(0x33, pin, mode, out, 50))
    port.write(command(0x34))
    time.sleep(0.45)


def capture(port: serial.Serial, trig, edge, pre, blocks=32, rate=6):
    trig_ch = 0xFF if trig is None else trig
    cfg = (edge & 0x03) | ((pre & 0x03) << 4)
    started = time.time()
    port.write(command(0x20, rate, trig_ch, cfg, blocks))
    frame = read_frame(port, timeout_s=8.0)
    elapsed = time.time() - started
    if frame is None:
        raise RuntimeError("no Bench capture frame")
    return parse_bench(frame), elapsed


def check_alignment(data: dict, edge: int, pre: int, failures: list[str], label: str) -> None:
    trig = data["trig_index"]
    expected = {0: 0, 1: 8192, 2: 16384, 3: 24576}[pre]
    if trig != expected:
        failures.append(f"{label}: trig_index {trig}, expected {expected}")
    if not (data["flags"] & 0x01):
        failures.append(f"{label}: TRIGGERED flag missing (flags=0x{data['flags']:02x})")
    if data["flags"] & 0x02:
        failures.append(f"{label}: AUTO flag set")
    bits = channel_bits(data["digital"], 6)
    if 0 < trig < len(bits):
        prev, cur = bits[trig - 1], bits[trig]
        if edge == 1 and not (prev == 0 and cur == 1):
            failures.append(f"{label}: rising mismatch at {trig}: {prev}->{cur}")
        elif edge == 0 and not (prev == 1 and cur == 0):
            failures.append(f"{label}: falling mismatch at {trig}: {prev}->{cur}")
        elif edge == 2 and prev == cur:
            failures.append(f"{label}: any-edge mismatch at {trig}: {prev}->{cur}")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", default="COM13")
    args = ap.parse_args()
    failures: list[str] = []
    port = serial.Serial(args.port, 115200, timeout=0.2)
    time.sleep(0.4)
    port.reset_input_buffer()

    try:
        # Configure first: applying a channel config disables self-test.
        configure(port, DEFAULT)
        port.write(command(0x32, 1))  # self-test on
        time.sleep(0.25)

        print("== edge / pretrigger matrix, D6 ==")
        for edge in (1, 0, 2):
            for pre in (0, 1, 2, 3):
                data, dt = capture(port, 6, edge, pre)
                label = f"{EDGE_LABELS[edge]} {PRE_LABELS[pre]}"
                check_alignment(data, edge, pre, failures, label)
                print(
                    f"  {label:<17} trig={data['trig_index']:<6} "
                    f"flags=0x{data['flags']:02x} {dt * 1000:.0f} ms"
                )

        print("== free run ==")
        data, dt = capture(port, None, 1, 2)
        if data["flags"] & 0x03:
            failures.append(f"free run: flags=0x{data['flags']:02x}, expected no trigger/auto")
        if data["trig_index"] != 0:
            failures.append(f"free run: trig_index={data['trig_index']}, expected 0")
        print(f"  trig={data['trig_index']} flags=0x{data['flags']:02x} {dt * 1000:.0f} ms")

        print("== AD pin is not a digital trigger (expected AUTO) ==")
        data, dt = capture(port, 0, 1, 2)
        if not (data["flags"] & 0x02):
            failures.append(f"AD trigger: expected AUTO, flags=0x{data['flags']:02x}")
        if data["flags"] & 0x01:
            failures.append("AD trigger: unexpected TRIGGERED flag")
        print(f"  trig={data['trig_index']} flags=0x{data['flags']:02x} {dt * 1000:.0f} ms")

        print("== DO pin can be a trigger source (D6 DO 10 kHz) ==")
        port.write(command(0x32, 0))  # self-test off
        time.sleep(0.2)
        configure(port, [(0, 2), (1, 2), (2, 2), (3, 2), (4, 2), (5, 2), (6, 3), (7, 2)], {6: 3})
        data, dt = capture(port, 6, 1, 2)
        check_alignment(data, 1, 2, failures, "D6 DO trigger")
        print(f"  trig={data['trig_index']} flags=0x{data['flags']:02x} {dt * 1000:.0f} ms")

        print("== slow/constant trigger source (D6 DO low, expected AUTO) ==")
        configure(port, [(0, 2), (1, 2), (2, 2), (3, 2), (4, 2), (5, 2), (6, 3), (7, 2)], {6: 0})
        data, dt = capture(port, 6, 1, 2, blocks=8)
        if not (data["flags"] & 0x02):
            failures.append(f"constant source: AUTO flag missing (flags=0x{data['flags']:02x})")
        if data["flags"] & 0x01:
            failures.append("constant source: unexpected TRIGGERED flag")
        print(f"  trig={data['trig_index']} flags=0x{data['flags']:02x} {dt * 1000:.0f} ms")
    finally:
        port.write(command(0x32, 0))
        time.sleep(0.2)
        configure(port, DEFAULT)
        port.close()

    if failures:
        print("\nFAIL:", file=sys.stderr)
        for failure in failures:
            print(f"  - {failure}", file=sys.stderr)
        return 1
    print("\nPASS: trigger matrix")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
