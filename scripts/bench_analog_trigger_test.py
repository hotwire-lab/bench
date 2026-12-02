#!/usr/bin/env python3
"""Verify ADC-threshold triggering on D0/D1 with firmware 0.3+.

Also checks that the D5 loopback edge and the D0 threshold crossing stay within
roughly one 64-sample ADC DMA frame of the reported trigger position.
"""

from __future__ import annotations

import argparse
import sys
import time

import serial

from bench_test import command, edge_indices, parse_bench, read_frame

DEFAULT = [(0, 1), (1, 1), (2, 2), (3, 2), (4, 2), (5, 2), (6, 2), (7, 2)]


def configure(port: serial.Serial, modes, outputs=None):
    outputs = outputs or {}
    for pin in range(8):
        mode = dict(modes).get(pin, 2)
        out = outputs.get(pin, 0)
        port.write(command(0x33, pin, mode, out, 50))
    port.write(command(0x34))
    time.sleep(0.45)


def set_level(port: serial.Serial, level_mv: int):
    port.write(command(0x35, level_mv & 0xFF, (level_mv >> 8) & 0xFF))
    time.sleep(0.05)


def capture(
    port: serial.Serial,
    trig_ch: int,
    edge: int,
    pre: int = 2,
    rate: int = 6,
    blocks: int = 32,
) -> dict:
    trig_cfg = 0x04 | (edge & 0x03) | ((pre & 0x03) << 4)
    port.write(command(0x20, rate, trig_ch, trig_cfg, blocks))
    frame = read_frame(port)
    if frame is None:
        raise RuntimeError("no Bench capture frame")
    return parse_bench(frame)


def frequency(values: list[int], rate: float) -> float:
    edges = edge_indices(values)
    if len(edges) < 4:
        return 0.0
    half = (edges[-1] - edges[0]) / (len(edges) - 1)
    return rate / (2.0 * half) if half else 0.0


def last_crossing(
    values: list[int], level: int, trig_index: int, edge: int
) -> int | None:
    """Return the last threshold crossing at or before the trigger index."""
    for i in range(min(trig_index, len(values) - 1), 0, -1):
        prev, cur = values[i - 1], values[i]
        if edge == 1:
            hit = prev < level <= cur
        elif edge == 0:
            hit = prev > level >= cur
        else:
            hit = (prev < level <= cur) or (prev > level >= cur)
        if hit:
            return i
    return None


def last_digital_edge(bits: list[int], trig_index: int, edge: int) -> int | None:
    for i in range(min(trig_index, len(bits) - 1), 0, -1):
        if edge == 1:
            hit = bits[i - 1] == 0 and bits[i] == 1
        elif edge == 0:
            hit = bits[i - 1] == 1 and bits[i] == 0
        else:
            hit = bits[i] != bits[i - 1]
        if hit:
            return i
    return None


def first_crossing(
    values: list[int], level: int, trig_index: int, edge: int
) -> int | None:
    """Return the first threshold crossing at or after the trigger index."""
    for i in range(max(1, min(trig_index, len(values) - 1)), len(values)):
        prev, cur = values[i - 1], values[i]
        if edge == 1:
            hit = prev < level <= cur
        elif edge == 0:
            hit = prev > level >= cur
        else:
            hit = (prev < level <= cur) or (prev > level >= cur)
        if hit:
            return i
    return None


def first_digital_edge(bits: list[int], trig_index: int, edge: int) -> int | None:
    for i in range(max(1, min(trig_index, len(bits) - 1)), len(bits)):
        if edge == 1:
            hit = bits[i - 1] == 0 and bits[i] == 1
        elif edge == 0:
            hit = bits[i - 1] == 1 and bits[i] == 0
        else:
            hit = bits[i] != bits[i - 1]
        if hit:
            return i
    return None


def check_alignment(
    data: dict,
    ch: int,
    edge: int,
    level: int,
    label: str,
    failures: list[str],
    check_digital: bool = True,
) -> None:
    """The nearest crossing must sit on the reported trigger position."""
    adc_trig = data["adc_q16"] >> 16
    values = data["analog"].get(ch, [])
    candidates = [
        c
        for c in (
            last_crossing(values, level, adc_trig, edge),
            first_crossing(values, level, adc_trig, edge),
        )
        if c is not None
    ]
    cross = min(candidates, key=lambda c: abs(c - adc_trig)) if candidates else None
    adc_delta = None if cross is None else cross - adc_trig
    if cross is None:
        failures.append(f"{label}: no analog crossing near the trigger")
    elif abs(adc_delta) > 8:
        failures.append(
            f"{label}: nearest analog crossing {adc_delta:+d} samples from trigger "
            "(expected within 8)"
        )

    if not check_digital:
        print(f"  alignment: ADC {adc_delta:+d} samples" if adc_delta is not None else "  alignment: no ADC crossing")
        return
    if data["trig_index"] == 0:
        print(
            f"  alignment: ADC {adc_delta:+d} samples "
            "(no pre-trigger sample for the D5 edge)"
        )
        return
    bits = [(byte >> 5) & 1 for byte in data["digital"]]
    candidates = [
        e
        for e in (
            last_digital_edge(bits, data["trig_index"], edge),
            first_digital_edge(bits, data["trig_index"], edge),
        )
        if e is not None
    ]
    dedge = (
        min(candidates, key=lambda e: abs(e - data["trig_index"]))
        if candidates
        else None
    )
    if dedge is None:
        failures.append(f"{label}: no D5 digital edge near the trigger")
        return
    dig_us = abs(dedge - data["trig_index"]) * 1e6 / data["dig_rate"]
    print(
        f"  alignment: ADC {adc_delta:+d} samples, "
        f"D5 edge {dig_us:.0f} us from trigger"
    )
    if dig_us > 250.0:
        failures.append(f"{label}: D5 edge {dig_us:.0f} us from trigger")


def check_trigger(
    data: dict, label: str, failures: list[str], expected_index: int = 16384
) -> None:
    if not (data["flags"] & 0x01):
        failures.append(f"{label}: TRIGGERED flag missing (flags=0x{data['flags']:02x})")
    if data["flags"] & 0x02:
        failures.append(f"{label}: AUTO timeout")
    if data["trig_index"] != expected_index:
        failures.append(f"{label}: trig_index {data['trig_index']} != {expected_index}")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", default="COM13")
    args = ap.parse_args()
    failures: list[str] = []
    port = serial.Serial(args.port, 115200, timeout=0.2)
    time.sleep(0.4)
    port.reset_input_buffer()

    try:
        port.write(command(0x32, 0))
        configure(
            port,
            [(0, 1), (1, 1), (2, 2), (3, 2), (4, 2), (5, 3), (6, 2), (7, 2)],
            {5: 2},  # D5 = 1 kHz, wired to D0
        )
        set_level(port, 1650)

        for edge, label in ((1, "rising"), (0, "falling"), (2, "any")):
            data = capture(port, 0, edge)
            check_trigger(data, f"D0 {label}", failures)
            a0 = data["analog"].get(0, [])
            f0 = frequency([1 if value > 1650 else 0 for value in a0], data["adc_ch"])
            print(f"D0 {label:<7} flags=0x{data['flags']:02x} freq={f0:.1f} Hz")
            if not (950.0 <= f0 <= 1050.0):
                failures.append(f"D0 {label} frequency {f0:.1f} Hz")
            check_alignment(data, 0, edge, 1650, f"D0 {label}", failures)

        for pre, expected in ((0, 0), (1, 8192), (2, 16384), (3, 24576)):
            data = capture(port, 0, 1, pre=pre)
            check_trigger(data, f"D0 pre={pre}", failures, expected)
            check_alignment(data, 0, 1, 1650, f"D0 pre={pre}", failures)
            print(f"D0 pre={pre}       trig={data['trig_index']} flags=0x{data['flags']:02x}")

        data = capture(port, 0, 1, pre=2, rate=2, blocks=8)
        check_trigger(data, "D0 low-speed", failures, 4096)
        check_alignment(data, 0, 1, 1650, "D0 low-speed", failures)
        print(f"D0 low-speed   trig={data['trig_index']} flags=0x{data['flags']:02x}")

        # Slow digital timebases previously truncated the analog vector from
        # the start of the ring. The window must now be centred on the trigger.
        for rate, blocks, expected, check_digital, label in (
            (1, 8, 4096, True, "10 kHz"),
            (0, 1, 512, False, "1 kHz"),
        ):
            data = capture(port, 0, 1, pre=2, rate=rate, blocks=blocks)
            check_trigger(data, f"D0 {label}", failures, expected)
            check_alignment(
                data, 0, 1, 1650, f"D0 {label}", failures, check_digital
            )
            a0 = data["analog"].get(0, [])
            trig = data["adc_q16"] >> 16
            centered = 0.4 * len(a0) <= trig <= 0.6 * len(a0) if a0 else False
            if not centered:
                failures.append(
                    f"D0 {label}: analog trigger at {trig}/{len(a0)} is not centred"
                )
            f0 = frequency([1 if value > 1650 else 0 for value in a0], data["adc_ch"])
            print(
                f"D0 {label:<7} trig={data['trig_index']} adc={len(a0)} "
                f"adctrig={trig} freq={f0:.1f} Hz"
            )
            if not (950.0 <= f0 <= 1050.0):
                failures.append(f"D0 {label} frequency {f0:.1f} Hz")

        set_level(port, 3300)
        data = capture(port, 0, 1)
        if not (data["flags"] & 0x02):
            failures.append("above-signal level: AUTO flag missing")
        if data["flags"] & 0x01:
            failures.append("above-signal level: unexpected TRIGGERED")
        print(f"level 3300 mV flags=0x{data['flags']:02x} (expected AUTO)")

        set_level(port, 1650)
        configure(port, DEFAULT)
        port.write(command(0x32, 1))  # D1 self-test = 2 kHz
        time.sleep(0.25)
        data = capture(port, 1, 1)
        check_trigger(data, "D1 rising", failures)
        a1 = data["analog"].get(1, [])
        f1 = frequency([1 if value > 1650 else 0 for value in a1], data["adc_ch"])
        print(f"D1 rising  flags=0x{data['flags']:02x} freq={f1:.1f} Hz")
        if not (1900.0 <= f1 <= 2100.0):
            failures.append(f"D1 frequency {f1:.1f} Hz")
    finally:
        port.write(command(0x32, 0))
        configure(port, DEFAULT)
        port.close()

    if failures:
        print("FAIL:", file=sys.stderr)
        for failure in failures:
            print(f"  - {failure}", file=sys.stderr)
        return 1
    print("PASS: ADC threshold trigger")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
