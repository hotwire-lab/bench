#![allow(clippy::needless_range_loop)]

use std::collections::HashMap;

use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::JsCast;

use crate::protocol::decoders::DecodedFrameAnnotation;
use crate::protocol::time_format::format_frequency;
use crate::protocol::types::{
    CaptureDataFrame, BENCH_FLAG_ADC_CLIP, BENCH_FLAG_ADC_OVERRUN, BENCH_FLAG_GEN_ON,
    BENCH_FLAG_SELFTEST, CHANNELS,
};

#[derive(Debug, Clone, Copy)]
pub enum WaveformCommand {
    ZoomIn,
    ZoomOut,
    PanByFraction(f64),
    FitAll,
    JumpToTrigger,
    ToggleCursors,
    FocusSampleRange { start: usize, end: usize },
}

#[derive(Debug, Clone, Copy)]
struct View {
    start_us: f64,
    span_us: f64,
}

fn nice_step(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        return 1.0;
    }
    let exp = raw.log10().floor();
    let base = 10f64.powf(exp);
    let n = raw / base;
    if n <= 1.0 {
        base
    } else if n <= 2.0 {
        2.0 * base
    } else if n <= 5.0 {
        5.0 * base
    } else {
        10.0 * base
    }
}

fn format_time_us(us: f64) -> String {
    if us.abs() < 1.0 {
        format!("{:.0} ns", us * 1000.0)
    } else if us.abs() < 1000.0 {
        format!("{:.3} µs", us)
    } else if us.abs() < 1_000_000.0 {
        format!("{:.3} ms", us / 1000.0)
    } else {
        format!("{:.3} s", us / 1_000_000.0)
    }
}

#[component]
pub fn BenchCanvas(
    capture: RwSignal<Option<CaptureDataFrame>>,
    capturing: RwSignal<bool>,
    decoded_frames: Memo<Vec<DecodedFrameAnnotation>>,
    selected_frame_id: RwSignal<Option<u32>>,
    on_select_frame: Callback<DecodedFrameAnnotation>,
    channel_labels: RwSignal<[String; 8]>,
    command: RwSignal<Option<(u64, WaveformCommand)>>,
) -> impl IntoView {
    let canvas_ref = NodeRef::<html::Canvas>::new();
    let view = RwSignal::new(View {
        start_us: -16_000.0,
        span_us: 32_000.0,
    });
    let cursor_us = RwSignal::new(None::<f64>);
    let show_cursors = RwSignal::new(false);
    let mouse_us = RwSignal::new(None::<f64>);
    let pointers: StoredValue<HashMap<i32, (f64, f64)>> = StoredValue::new(HashMap::new());
    let pinch_start: StoredValue<Option<(f64, f64, f64)>> = StoredValue::new(None);
    let drag_start: StoredValue<Option<(f64, f64, f64)>> = StoredValue::new(None);
    let prev_capture_len = StoredValue::new(0usize);

    let fit = move || {
        let Some(cap) = capture.get_untracked() else {
            return;
        };
        let rate = cap.sample_rate_hz.max(1) as f64;
        let total_us = cap.samples.len() as f64 / rate * 1_000_000.0;
        let start = -(cap.trigger_index as f64 / rate * 1_000_000.0);
        view.set(View {
            start_us: start,
            span_us: total_us.max(1.0),
        });
    };

    Effect::new(move |_| {
        let Some(cap) = capture.get() else {
            return;
        };
        if cap.samples.len() != prev_capture_len.get_value() || prev_capture_len.get_value() == 0 {
            prev_capture_len.set_value(cap.samples.len());
            fit();
        }
    });

    Effect::new(move |_| {
        if let Some((_, cmd)) = command.get() {
            match cmd {
                WaveformCommand::ZoomIn => {
                    view.update(|v| {
                        v.start_us += v.span_us * 0.15;
                        v.span_us *= 0.7;
                    });
                }
                WaveformCommand::ZoomOut => {
                    view.update(|v| {
                        v.start_us -= v.span_us * 0.2142857;
                        v.span_us *= 1.0 / 0.7;
                    });
                }
                WaveformCommand::PanByFraction(f) => {
                    view.update(|v| v.start_us += v.span_us * f);
                }
                WaveformCommand::FitAll => fit(),
                WaveformCommand::JumpToTrigger => {
                    view.update(|v| v.start_us = -v.span_us * 0.5);
                }
                WaveformCommand::ToggleCursors => {
                    show_cursors.update(|v| *v = !*v);
                }
                WaveformCommand::FocusSampleRange { start, end } => {
                    if let Some(cap) = capture.get_untracked() {
                        let rate = cap.sample_rate_hz.max(1) as f64;
                        let a = (start as f64 - cap.trigger_index as f64) / rate * 1_000_000.0;
                        let b = (end as f64 - cap.trigger_index as f64) / rate * 1_000_000.0;
                        view.set(View {
                            start_us: a - (b - a) * 0.15,
                            span_us: (b - a).abs().max(1.0) * 1.3,
                        });
                    }
                }
            }
        }
    });

    let draw = move || {
        let Some(canvas) = canvas_ref.get_untracked() else {
            return;
        };
        let rect = canvas.get_bounding_client_rect();
        let width = rect.width().floor().max(160.0);
        let height = rect.height().floor().max(220.0);
        let dpr = hotwire_core::web::capped_device_pixel_ratio();
        let target_w = (width * dpr).round() as u32;
        let target_h = (height * dpr).round() as u32;
        if canvas.width() != target_w || canvas.height() != target_h {
            canvas.set_width(target_w);
            canvas.set_height(target_h);
        }
        let Ok(Some(ctx_obj)) = canvas.get_context("2d") else {
            return;
        };
        let Ok(ctx) = ctx_obj.dyn_into::<web_sys::CanvasRenderingContext2d>() else {
            return;
        };
        let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);

        let v = view.get_untracked();
        let cap_opt = capture.get_untracked();
        let frames = decoded_frames.get_untracked();
        let labels = channel_labels.get_untracked();
        let sel = selected_frame_id.get_untracked();
        let cursor = cursor_us.get_untracked();
        let mouse = mouse_us.get_untracked();

        let time_to_x = |t: f64| ((t - v.start_us) / v.span_us) * width;
        let x_to_time = |x: f64| v.start_us + (x / width) * v.span_us;

        ctx.set_fill_style_str("#0b0e12");
        ctx.fill_rect(0.0, 0.0, width, height);

        let ruler_h = 28.0;
        let analog_h = if cap_opt.as_ref().and_then(|c| c.analog.as_ref()).is_some() {
            (height * 0.32).clamp(90.0, 220.0)
        } else {
            0.0
        };
        let digital_top = ruler_h + analog_h;
        let lane_h = ((height - digital_top) / 8.0).max(18.0);

        ctx.set_fill_style_str("#11151b");
        ctx.fill_rect(0.0, 0.0, width, ruler_h);

        // Time grid + ruler
        let step = nice_step(v.span_us / ((width / 100.0).max(3.0)));
        let first = (v.start_us / step).ceil() as i64;
        let last = ((v.start_us + v.span_us) / step).floor() as i64;
        ctx.set_font("11px 'IBM Plex Mono', ui-monospace, monospace");
        ctx.set_text_baseline("middle");
        ctx.set_text_align("left");
        for k in first..=last {
            let t = k as f64 * step;
            let x = time_to_x(t).round() + 0.5;
            if x < 0.0 || x > width {
                continue;
            }
            ctx.set_stroke_style_str("#1e2633");
            ctx.set_line_width(1.0);
            ctx.begin_path();
            ctx.move_to(x, ruler_h);
            ctx.line_to(x, height);
            ctx.stroke();
            ctx.set_stroke_style_str("#485058");
            ctx.begin_path();
            ctx.move_to(x, ruler_h - 6.0);
            ctx.line_to(x, ruler_h);
            ctx.stroke();
            ctx.set_fill_style_str("#8b949e");
            let _ = ctx.fill_text(&format_time_us(t), x + 4.0, ruler_h / 2.0);
        }

        // Trigger line at t=0
        let tx = time_to_x(0.0).round() + 0.5;
        if tx >= 0.0 && tx <= width {
            ctx.set_stroke_style_str("#f0883e");
            ctx.set_line_width(1.25);
            ctx.begin_path();
            ctx.move_to(tx, ruler_h);
            ctx.line_to(tx, height);
            ctx.stroke();
        }

        let Some(cap) = cap_opt.as_ref() else {
            ctx.set_fill_style_str("#7d8796");
            ctx.set_font("13px 'IBM Plex Mono', ui-monospace, monospace");
            ctx.set_text_align("center");
            let msg = if capturing.get_untracked() {
                "Capturing / waiting for trigger…"
            } else {
                "Connect USB or launch Demo, then Capture (Space)"
            };
            let _ = ctx.fill_text(msg, width / 2.0, height / 2.0);
            return;
        };

        if cap.samples.is_empty() {
            return;
        }
        let dig_rate = cap.sample_rate_hz.max(1) as f64;
        let trig = cap.trigger_index as f64;
        let sample_time_us = |i: usize| ((i as f64) - trig) / dig_rate * 1_000_000.0;
        let time_to_sample = |t: f64| trig + t / 1_000_000.0 * dig_rate;
        let total = cap.samples.len();

        // Analog lanes
        if let Some(analog) = cap.analog.as_ref() {
            let ch_colors = ["#58a6ff", "#3fb950"];
            let lane_height = analog_h / 2.0;
            for ch in 0..2 {
                let y0 = ruler_h + ch as f64 * lane_height;
                let y1 = y0 + lane_height;
                ctx.set_fill_style_str(if ch == 0 { "#0d1219" } else { "#0a0f15" });
                ctx.fill_rect(0.0, y0, width, lane_height);
                ctx.set_stroke_style_str("#1b212b");
                ctx.begin_path();
                ctx.move_to(0.0, y1 - 0.5);
                ctx.line_to(width, y1 - 0.5);
                ctx.stroke();

                let data = &analog.channels_mv[ch];
                if data.is_empty() {
                    continue;
                }
                let t_start = x_to_time(0.0);
                let t_end = x_to_time(width);
                let idx0 = (analog.trigger_index
                    + t_start / 1_000_000.0 * analog.sample_rate_hz as f64)
                    .floor()
                    .max(0.0) as usize;
                let idx1 = (analog.trigger_index
                    + t_end / 1_000_000.0 * analog.sample_rate_hz as f64)
                    .ceil()
                    .min(data.len() as f64) as usize;
                let a = idx0.min(data.len().saturating_sub(1));
                let b = idx1.max(a + 1).min(data.len());
                let mut lo = f32::INFINITY;
                let mut hi = f32::NEG_INFINITY;
                for &mv in &data[a..b] {
                    lo = lo.min(mv);
                    hi = hi.max(mv);
                }
                if !lo.is_finite() || !hi.is_finite() {
                    lo = 0.0;
                    hi = 3300.0;
                }
                if hi - lo < 50.0 {
                    lo -= 25.0;
                    hi += 25.0;
                }
                let pad = 7.0;
                let y_from_mv = |mv: f32| {
                    y1 - pad - (((mv - lo) / (hi - lo)) as f64) * (lane_height - 2.0 * pad)
                };
                let zero_y = y_from_mv(0.0);
                if zero_y > y0 && zero_y < y1 {
                    ctx.set_stroke_style_str("#2a3340");
                    ctx.begin_path();
                    ctx.move_to(0.0, zero_y);
                    ctx.line_to(width, zero_y);
                    ctx.stroke();
                }
                ctx.set_stroke_style_str(ch_colors[ch]);
                ctx.set_line_width(1.5);
                ctx.begin_path();
                let mut started = false;
                let step_px = ((b - a) as f64 / width).max(1.0) as usize;
                let mut i = a;
                while i < b {
                    let t = ((i as f64) - analog.trigger_index) / analog.sample_rate_hz as f64
                        * 1_000_000.0
                        + analog.skew_us[ch] as f64;
                    let x = time_to_x(t);
                    let y = y_from_mv(data[i]);
                    if !started {
                        ctx.move_to(x, y);
                        started = true;
                    } else {
                        ctx.line_to(x, y);
                    }
                    i += step_px.max(1);
                }
                if started {
                    ctx.stroke();
                }
                let label = format!(
                    "A{} {}  {:.0}–{:.0} mV",
                    ch,
                    labels.get(ch).map(|s| s.as_str()).unwrap_or(""),
                    lo,
                    hi
                );
                ctx.set_fill_style_str("rgba(11, 14, 18, 0.78)");
                ctx.fill_rect(2.0, y0 + 2.0, 176.0, 15.0);
                ctx.set_fill_style_str(ch_colors[ch]);
                ctx.set_font("10.5px 'IBM Plex Mono', ui-monospace, monospace");
                ctx.set_text_align("left");
                let _ = ctx.fill_text(&label, 6.0, y0 + 13.0);
            }
        }

        // Digital lanes
        let px_per_sample = width / (v.span_us / 1_000_000.0 * dig_rate);
        for ch in 0..8 {
            let y0 = digital_top + ch as f64 * lane_h;
            let y1 = y0 + lane_h;
            ctx.set_fill_style_str(if ch % 2 == 0 { "#0b0e12" } else { "#0f131a" });
            ctx.fill_rect(0.0, y0, width, lane_h);
            ctx.set_stroke_style_str("#1b212b");
            ctx.begin_path();
            ctx.move_to(0.0, y1 - 0.5);
            ctx.line_to(width, y1 - 0.5);
            ctx.stroke();

            let pad = (lane_h * 0.22).clamp(3.0, 8.0);
            let y_hi = y0 + pad;
            let y_lo = y1 - pad;
            ctx.set_stroke_style_str(CHANNELS[ch].color);
            ctx.set_line_width(1.5);

            if px_per_sample >= 1.0 {
                let i0 = time_to_sample(v.start_us).floor().max(0.0) as usize;
                let i1 = time_to_sample(v.start_us + v.span_us)
                    .ceil()
                    .min(total as f64) as usize;
                let i1 = i1.max(i0 + 1).min(total);
                if i0 < total && i1 > i0 {
                    ctx.begin_path();
                    let mut prev = (cap.samples[i0] >> ch) & 1 != 0;
                    ctx.move_to(
                        time_to_x(sample_time_us(i0)),
                        if prev { y_hi } else { y_lo },
                    );
                    for i in (i0 + 1)..i1 {
                        let bit = (cap.samples[i] >> ch) & 1 != 0;
                        if bit != prev {
                            let x = time_to_x(sample_time_us(i));
                            ctx.line_to(x, if prev { y_hi } else { y_lo });
                            ctx.line_to(x, if bit { y_hi } else { y_lo });
                            prev = bit;
                        }
                    }
                    ctx.line_to(
                        time_to_x(sample_time_us(i1 - 1)),
                        if prev { y_hi } else { y_lo },
                    );
                    ctx.stroke();
                }
            } else {
                for x in 0..width as usize {
                    let t0 = v.start_us + (x as f64 / width) * v.span_us;
                    let t1 = v.start_us + ((x + 1) as f64 / width) * v.span_us;
                    let a = time_to_sample(t0).floor().max(0.0) as usize;
                    let b = time_to_sample(t1).ceil().max(0.0) as usize;
                    let b = b.min(total);
                    if a >= b {
                        continue;
                    }
                    let mut any_hi = false;
                    let mut any_lo = false;
                    for &s in &cap.samples[a..b] {
                        if (s >> ch) & 1 != 0 {
                            any_hi = true;
                        } else {
                            any_lo = true;
                        }
                    }
                    if any_hi && any_lo {
                        ctx.set_stroke_style_str(CHANNELS[ch].color);
                        ctx.begin_path();
                        ctx.move_to(x as f64 + 0.5, y_hi);
                        ctx.line_to(x as f64 + 0.5, y_lo);
                        ctx.stroke();
                    } else {
                        ctx.set_fill_style_str(CHANNELS[ch].color);
                        ctx.fill_rect(x as f64, if any_hi { y_hi } else { y_lo } - 0.75, 1.0, 1.5);
                    }
                }
            }

            let label = format!(
                "{} {}",
                CHANNELS[ch].label,
                labels.get(ch).map(|s| s.as_str()).unwrap_or("")
            );
            ctx.set_fill_style_str("rgba(11, 14, 18, 0.72)");
            ctx.fill_rect(2.0, y0 + 1.0, 92.0, 13.0);
            ctx.set_fill_style_str("#7d8796");
            ctx.set_font("10px 'IBM Plex Mono', ui-monospace, monospace");
            ctx.set_text_align("left");
            let _ = ctx.fill_text(&label, 4.0, y0 + 10.0);
        }

        // Decoder bubbles on top of digital lanes
        for frame in &frames {
            let t0 = (frame.start_sample as f64 - trig) / dig_rate * 1_000_000.0;
            let t1 = (frame.end_sample as f64 - trig) / dig_rate * 1_000_000.0;
            let x0 = time_to_x(t0);
            let x1 = time_to_x(t1).max(x0 + 2.0);
            if x1 < 0.0 || x0 > width {
                continue;
            }
            let ch = frame.channel.min(7);
            let y0 = digital_top + ch as f64 * lane_h;
            let bh = (lane_h * 0.38).clamp(10.0, 15.0);
            let by = y0 + lane_h - bh - 2.0;
            let is_sel = sel == Some(frame.id);
            ctx.set_fill_style_str(if is_sel {
                "rgba(88,166,255,0.45)"
            } else {
                "rgba(57,197,207,0.24)"
            });
            ctx.fill_rect(x0.min(width), by, (x1 - x0).min(width), bh);
            if x1 - x0 > 34.0 {
                ctx.set_fill_style_str("#c5f7fa");
                ctx.set_font("9.5px 'IBM Plex Mono', ui-monospace, monospace");
                ctx.set_text_align("left");
                let _ = ctx.fill_text(&frame.label, x0 + 2.0, by + bh / 2.0);
            }
        }

        // Cursor / mouse readout
        let active = cursor.or(mouse);
        if let Some(t) = active {
            let x = time_to_x(t).round() + 0.5;
            ctx.set_stroke_style_str(if cursor.is_some() {
                "#e3b341"
            } else {
                "#485058"
            });
            ctx.set_line_width(1.0);
            ctx.begin_path();
            ctx.move_to(x, ruler_h);
            ctx.line_to(x, height);
            ctx.stroke();
            if let Some(cap) = cap_opt.as_ref() {
                let s = time_to_sample(t).round().max(0.0) as usize;
                let bits = cap
                    .samples
                    .get(s.min(cap.samples.len().saturating_sub(1)))
                    .copied()
                    .unwrap_or(0);
                let mut txt = format!("t = {}  D7..D0 = {:08b}", format_time_us(t), bits);
                if let Some(a) = cap.analog.as_ref() {
                    let idx = (a.trigger_index + t / 1_000_000.0 * a.sample_rate_hz as f64).round();
                    if idx >= 0.0 && (idx as usize) < a.channels_mv[0].len() {
                        let i = idx as usize;
                        txt.push_str(&format!(
                            "  A0={:.0} mV A1={:.0} mV",
                            a.channels_mv[0][i],
                            a.channels_mv[1].get(i).copied().unwrap_or(0.0)
                        ));
                    }
                }
                ctx.set_fill_style_str("#c9d1d9");
                ctx.set_font("10.5px 'IBM Plex Mono', ui-monospace, monospace");
                ctx.set_text_align("right");
                let _ = ctx.fill_text(&txt, width - 6.0, ruler_h / 2.0);
            }
        }

        // Timing badge
        if let Some(tb) = cap.timebase.as_ref() {
            ctx.set_fill_style_str("#8b949e");
            ctx.set_font("10px 'IBM Plex Mono', ui-monospace, monospace");
            ctx.set_text_align("right");
            let mut badge = format!(
                "DIG {} · ADC {} · TRIG ±{:.2} µs",
                format_frequency(tb.digital_rate_hz as f64),
                format_frequency(tb.adc_channel_rate_hz as f64),
                0.5e6 / tb.digital_rate_hz.max(1) as f32
            );
            if tb.flags & BENCH_FLAG_ADC_OVERRUN != 0 {
                badge.push_str(" · ADC OVERRUN");
            } else if tb.flags & BENCH_FLAG_ADC_CLIP != 0 {
                badge.push_str(" · ADC CLIP");
            } else if tb.flags & BENCH_FLAG_SELFTEST != 0 {
                badge.push_str(" · SELF-TEST");
            } else if tb.flags & BENCH_FLAG_GEN_ON != 0 {
                badge.push_str(" · GEN");
            }
            let _ = ctx.fill_text(&badge, width - 6.0, height - 6.0);
        }

        // selected frame hover outline
        if let Some(id) = sel {
            if let Some(frame) = frames.iter().find(|f| f.id == id) {
                ctx.set_stroke_style_str("#58a6ff");
                ctx.set_line_width(1.0);
                let t0 = (frame.start_sample as f64 - trig) / dig_rate * 1_000_000.0;
                let t1 = (frame.end_sample as f64 - trig) / dig_rate * 1_000_000.0;
                let x0 = time_to_x(t0);
                let x1 = time_to_x(t1).max(x0 + 2.0);
                let ch = frame.channel.min(7);
                let y0 = digital_top + ch as f64 * lane_h;
                ctx.stroke_rect(x0 - 1.0, y0 + 1.0, (x1 - x0) + 2.0, lane_h - 2.0);
            }
        }
    };

    // Draw whenever data/view changes
    Effect::new(move |_| {
        let _ = capture.get();
        let _ = view.get();
        let _ = cursor_us.get();
        let _ = show_cursors.get();
        let _ = mouse_us.get();
        let _ = decoded_frames.get();
        let _ = channel_labels.get();
        let _ = selected_frame_id.get();
        draw();
    });

    let canvas_ref2 = canvas_ref;
    let on_pointer_down = move |ev: web_sys::PointerEvent| {
        let _ = canvas_ref2.get_untracked().map(|c| {
            c.set_pointer_capture(ev.pointer_id()).ok();
        });
        let x = ev.offset_x() as f64;
        let y = ev.offset_y() as f64;
        pointers.update_value(|m| {
            m.insert(ev.pointer_id(), (x, y));
        });
        if pointers.get_value().len() == 1 {
            drag_start.set_value(Some((x, y, view.get_untracked().start_us)));
        } else if pointers.get_value().len() == 2 {
            let map = pointers.get_value();
            let mut it = map.values();
            let (a, b) = (it.next().unwrap(), it.next().unwrap());
            let d = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
            pinch_start.set_value(Some((
                d,
                view.get_untracked().start_us,
                view.get_untracked().span_us,
            )));
        }
    };

    let on_pointer_move = move |ev: web_sys::PointerEvent| {
        let x = ev.offset_x() as f64;
        let y = ev.offset_y() as f64;
        let width = canvas_ref
            .get_untracked()
            .map(|c| c.get_bounding_client_rect().width())
            .unwrap_or(640.0);
        let v = view.get_untracked();
        mouse_us.set(Some(v.start_us + (x / width.max(1.0)) * v.span_us));
        if !pointers.get_value().contains_key(&ev.pointer_id()) {
            return;
        }
        pointers.update_value(|m| {
            m.insert(ev.pointer_id(), (x, y));
        });
        let n = pointers.get_value().len();
        if n >= 2 {
            if let Some((d0, s0, span0)) = pinch_start.get_value() {
                let map = pointers.get_value();
                let mut it = map.values();
                let (a, b) = (it.next().unwrap(), it.next().unwrap());
                let d = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt().max(1.0);
                let ratio = (d0 / d).clamp(0.2, 5.0);
                let new_span = (span0 * ratio).clamp(10.0, 60_000_000.0);
                let center = s0 + span0 * 0.5;
                view.set(View {
                    start_us: center - new_span * 0.5,
                    span_us: new_span,
                });
            }
        } else if let Some((x0, _, s0)) = drag_start.get_value() {
            let dx = x - x0;
            let delta_us = -(dx / width.max(1.0)) * v.span_us;
            view.set(View {
                start_us: s0 + delta_us,
                span_us: v.span_us,
            });
        }
    };

    let on_pointer_up = move |ev: web_sys::PointerEvent| {
        pointers.update_value(|m| {
            m.remove(&ev.pointer_id());
        });
        if pointers.get_value().is_empty() {
            drag_start.set_value(None);
            pinch_start.set_value(None);
        }
    };

    let on_wheel = move |ev: web_sys::WheelEvent| {
        ev.prevent_default();
        let width = canvas_ref
            .get_untracked()
            .map(|c| c.get_bounding_client_rect().width())
            .unwrap_or(640.0);
        let x = ev.offset_x() as f64;
        let v = view.get_untracked();
        let anchor = v.start_us + (x / width.max(1.0)) * v.span_us;
        let factor = if ev.delta_y() > 0.0 { 1.18 } else { 1.0 / 1.18 };
        let new_span = (v.span_us * factor).clamp(10.0, 60_000_000.0);
        let frac = (anchor - v.start_us) / v.span_us;
        view.set(View {
            start_us: anchor - frac * new_span,
            span_us: new_span,
        });
    };

    let on_click = move |ev: web_sys::MouseEvent| {
        let width = canvas_ref
            .get_untracked()
            .map(|c| c.get_bounding_client_rect().width())
            .unwrap_or(640.0);
        let v = view.get_untracked();
        let t = v.start_us + (ev.offset_x() as f64 / width.max(1.0)) * v.span_us;
        cursor_us.set(Some(t));
        // Select a decoder frame if the click is on its bubble.
        if let Some(cap) = capture.get_untracked() {
            let rate = cap.sample_rate_hz.max(1) as f64;
            let s = (cap.trigger_index as f64 + t / 1_000_000.0 * rate).round() as usize;
            if let Some(frame) = decoded_frames
                .get_untracked()
                .into_iter()
                .find(|f| s >= f.start_sample && s <= f.end_sample)
            {
                on_select_frame.run(frame);
            }
        }
    };

    let on_dblclick = move |_| fit();

    view! {
        <canvas
            node_ref=canvas_ref
            class="bench-canvas"
            on:pointerdown=on_pointer_down
            on:pointermove=on_pointer_move
            on:pointerup=on_pointer_up
            on:pointercancel=on_pointer_up
            on:wheel=on_wheel
            on:click=on_click
            on:dblclick=on_dblclick
        />
    }
}
