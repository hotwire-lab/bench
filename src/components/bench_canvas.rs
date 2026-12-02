#![allow(clippy::needless_range_loop)]

use std::collections::HashMap;

use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::JsCast;

use crate::protocol::decoders::DecodedFrameAnnotation;
use crate::protocol::time_format::{format_duration, format_frequency};
use crate::protocol::types::{
    CaptureDataFrame, ChannelMode, ChannelSetup, BENCH_FLAG_ADC_CLIP, BENCH_FLAG_ADC_OVERRUN,
    BENCH_FLAG_GEN_ON, BENCH_FLAG_SELFTEST, CHANNELS,
};
use crate::view::{
    format_gain, format_vdiv, shift_offset, step_digital_gain, step_vdiv, ChannelView,
};

const TAG_W: f64 = 68.0;
const RULER_H: f64 = 28.0;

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

fn mode_of(setup: &[ChannelSetup; 8], pin: usize) -> ChannelMode {
    setup.get(pin).map(|c| c.mode).unwrap_or(ChannelMode::Off)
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
    channel_setup: RwSignal<[ChannelSetup; 8]>,
    channel_views: RwSignal<[ChannelView; 8]>,
    effective_vdivs: RwSignal<[f64; 8]>,
    selected_channel: RwSignal<Option<usize>>,
    on_views_changed: Callback<()>,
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
    let channel_drag: StoredValue<Option<(usize, f64, f64)>> = StoredValue::new(None);
    let tag_hits: StoredValue<Vec<(usize, f64, f64)>> = StoredValue::new(Vec::new());
    let auto_vdivs: StoredValue<[f64; 8]> = StoredValue::new([1000.0; 8]);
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
        if prev_capture_len.get_value() == 0 || cap.samples.len() != prev_capture_len.get_value() {
            prev_capture_len.set_value(cap.samples.len());
            fit();
        }
    });

    Effect::new(move |_| {
        if let Some((_, cmd)) = command.get() {
            match cmd {
                WaveformCommand::ZoomIn => view.update(|v| {
                    v.start_us += v.span_us * 0.15;
                    v.span_us *= 0.7;
                }),
                WaveformCommand::ZoomOut => view.update(|v| {
                    v.start_us -= v.span_us * 0.2142857;
                    v.span_us *= 1.0 / 0.7;
                }),
                WaveformCommand::PanByFraction(f) => view.update(|v| v.start_us += v.span_us * f),
                WaveformCommand::FitAll => fit(),
                WaveformCommand::JumpToTrigger => view.update(|v| v.start_us = -v.span_us * 0.5),
                WaveformCommand::ToggleCursors => show_cursors.update(|v| *v = !*v),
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
        let setup = channel_setup.get_untracked();
        let views = channel_views.get_untracked();
        let sel = selected_frame_id.get_untracked();
        let selected_pin = selected_channel.get_untracked();
        let cursor = cursor_us.get_untracked();
        let mouse = mouse_us.get_untracked();

        // Render the channel roles that were captured, not whatever the UI
        // setup happens to be now. This keeps loaded captures (and captures
        // taken before a mode change) coherent.
        let captured_modes = cap_opt
            .as_ref()
            .and_then(|cap| cap.timebase.as_ref())
            .map(|tb| {
                let mut modes = [ChannelMode::Off; 8];
                for (pin, mode) in modes.iter_mut().enumerate() {
                    *mode = match (tb.mode_mask >> (pin * 2)) & 0x3 {
                        1 => ChannelMode::Analog,
                        2 => ChannelMode::DigitalIn,
                        3 => ChannelMode::DigitalOut,
                        _ => ChannelMode::Off,
                    };
                }
                modes
            });
        let render_mode = |pin: usize| {
            captured_modes
                .map(|modes| modes[pin])
                .unwrap_or_else(|| mode_of(&setup, pin))
        };

        let time_to_x = |t: f64| TAG_W + ((t - v.start_us) / v.span_us) * (width - TAG_W);
        let x_to_time = |x: f64| v.start_us + ((x - TAG_W) / (width - TAG_W).max(1.0)) * v.span_us;

        ctx.set_fill_style_str("#0b0e12");
        ctx.fill_rect(0.0, 0.0, width, height);
        ctx.set_fill_style_str("#0c1015");
        ctx.fill_rect(0.0, 0.0, TAG_W, height);
        ctx.set_stroke_style_str("#1b212b");
        ctx.begin_path();
        ctx.move_to(TAG_W - 0.5, 0.0);
        ctx.line_to(TAG_W - 0.5, height);
        ctx.stroke();

        let ruler_h = RULER_H;
        let plot_top = ruler_h;
        let plot_h = (height - ruler_h).max(80.0);
        let px_per_div = plot_h / 8.0;
        let active_pins: Vec<usize> = (0..8).filter(|&p| render_mode(p).is_visible()).collect();
        let analog_pins: Vec<usize> = active_pins
            .iter()
            .copied()
            .filter(|&p| render_mode(p) == ChannelMode::Analog)
            .collect();
        let digital_pins: Vec<usize> = active_pins
            .iter()
            .copied()
            .filter(|&p| {
                matches!(
                    render_mode(p),
                    ChannelMode::DigitalIn | ChannelMode::DigitalOut
                )
            })
            .collect();
        let band_h = plot_h / active_pins.len().max(1) as f64;

        // Ruler + shared vertical grid
        ctx.set_fill_style_str("#11151b");
        ctx.fill_rect(TAG_W, 0.0, width - TAG_W, ruler_h);
        let step = nice_step(v.span_us / (((width - TAG_W) / 100.0).max(3.0)));
        let first = (v.start_us / step).ceil() as i64;
        let last = ((v.start_us + v.span_us) / step).floor() as i64;
        ctx.set_font("11px 'IBM Plex Mono', ui-monospace, monospace");
        ctx.set_text_baseline("middle");
        ctx.set_text_align("left");
        for k in first..=last {
            let t = k as f64 * step;
            let x = time_to_x(t).round() + 0.5;
            if x < TAG_W || x > width {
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

        // Scope graticule: 8 horizontal divisions across the whole plot.
        for d in 0..=8 {
            let y = plot_top + d as f64 * px_per_div;
            ctx.set_stroke_style_str(if d == 4 { "#2a3340" } else { "#161e29" });
            ctx.set_line_width(1.0);
            ctx.begin_path();
            ctx.move_to(TAG_W, y);
            ctx.line_to(width, y);
            ctx.stroke();
        }

        let mut hits = Vec::new();
        if let Some(cap) = cap_opt.as_ref() {
            let rate = cap.sample_rate_hz.max(1) as f64;
            let trig = cap.trigger_index as f64;
            let total = cap.samples.len();
            let sample_time = |i: usize| ((i as f64) - trig) / rate * 1_000_000.0;
            let x_to_sample = |x: f64| trig + x_to_time(x) / 1_000_000.0 * rate;
            // Time of analog sample 0 relative to the trigger line. A real
            // trigger uses the analog trigger index so the crossing sits on
            // the trigger line; free-run/timeout captures use device
            // timestamps so the retained window is placed at its real time.
            let analog_origin_us = if cap.triggered {
                cap.analog
                    .as_ref()
                    .map(|a| -a.trigger_index / a.sample_rate_hz.max(1) as f64 * 1_000_000.0)
                    .unwrap_or(0.0)
            } else {
                cap.timebase
                    .as_ref()
                    .map(|tb| tb.adc_t0_us as f64 - tb.trigger_us as f64)
                    .or_else(|| {
                        cap.analog.as_ref().map(|a| {
                            -a.trigger_index / a.sample_rate_hz.max(1) as f64 * 1_000_000.0
                        })
                    })
                    .unwrap_or(0.0)
            };

            // Analog channels share the full scope plot with the digital lanes.
            if !analog_pins.is_empty() {
                for &pin in &analog_pins {
                    let ai = active_pins.iter().position(|&p| p == pin).unwrap_or(0);
                    let meta = CHANNELS[pin];
                    let is_sel = selected_pin == Some(pin);
                    let data = cap
                        .analog
                        .as_ref()
                        .and_then(|a| a.channels.iter().position(|c| c.pin == pin as u8))
                        .map(|idx| {
                            let a = cap.analog.as_ref().unwrap();
                            (
                                &a.channels[idx].samples_mv,
                                a.skew_us.get(idx).copied().unwrap_or(0),
                            )
                        });
                    let default_y = plot_top + (ai as f64 + 0.5) * band_h + band_h * 0.25;
                    let ground = default_y + views[pin].offset_div * px_per_div;
                    let y_ground = ground.clamp(plot_top + 11.0, height - 11.0);

                    if is_sel {
                        ctx.set_fill_style_str("rgba(45, 212, 191, 0.18)");
                        ctx.fill_rect(2.0, y_ground - 12.0, TAG_W - 5.0, 24.0);
                        ctx.set_shadow_color("#2dd4bf");
                        ctx.set_shadow_blur(6.0);
                        ctx.set_stroke_style_str("#2dd4bf");
                        ctx.set_line_width(1.0);
                        ctx.stroke_rect(2.5, y_ground - 11.5, TAG_W - 6.0, 23.0);
                        ctx.set_shadow_blur(0.0);
                        ctx.set_shadow_color("rgba(0,0,0,0)");
                    } else {
                        ctx.set_fill_style_str("rgba(12, 16, 21, 0.92)");
                        ctx.fill_rect(3.0, y_ground - 11.0, TAG_W - 6.0, 22.0);
                    }
                    ctx.set_stroke_style_str(meta.color);
                    ctx.set_line_width(1.2);
                    ctx.begin_path();
                    ctx.move_to(TAG_W - 7.0, y_ground - 5.0);
                    ctx.line_to(TAG_W - 1.0, y_ground);
                    ctx.line_to(TAG_W - 7.0, y_ground + 5.0);
                    ctx.stroke();
                    ctx.set_fill_style_str(meta.color);
                    ctx.set_font("10px 'IBM Plex Mono', ui-monospace, monospace");
                    ctx.set_text_align("left");
                    let alias = labels.get(pin).map(|s| s.trim()).unwrap_or("");
                    let title = if alias.is_empty() {
                        format!("{} AD", meta.label)
                    } else {
                        format!("{} {} AD", meta.label, alias)
                    };
                    let _ = ctx.fill_text(&title, 5.0, y_ground - 2.0);
                    ctx.set_fill_style_str("#7d8796");
                    let _ = ctx.fill_text("drag ↕", 5.0, y_ground + 9.0);
                    hits.push((pin, y_ground - 12.0, y_ground + 12.0));

                    let Some((samples, skew)) = data else {
                        continue;
                    };
                    if samples.is_empty() {
                        continue;
                    }
                    let t0 = x_to_time(TAG_W);
                    let t1 = x_to_time(width);
                    let a_rate = cap
                        .analog
                        .as_ref()
                        .map(|a| a.sample_rate_hz.max(1) as f64)
                        .unwrap_or(1.0);
                    let first_idx = ((t0 - analog_origin_us) / 1_000_000.0 * a_rate)
                        .floor()
                        .max(0.0) as usize;
                    let last_idx = ((t1 - analog_origin_us) / 1_000_000.0 * a_rate)
                        .ceil()
                        .min(samples.len() as f64) as usize;
                    let a = first_idx.min(samples.len().saturating_sub(1));
                    let b = last_idx.max(a + 1).min(samples.len());
                    let auto_vdiv = if views[pin].vdiv_mv.is_none() {
                        let mut lo = f32::INFINITY;
                        let mut hi = f32::NEG_INFINITY;
                        for &mv in &samples[a..b] {
                            lo = lo.min(mv);
                            hi = hi.max(mv);
                        }
                        if !lo.is_finite() || !hi.is_finite() {
                            lo = 0.0;
                            hi = 3300.0;
                        }
                        let target_div = (band_h * 0.55 / px_per_div).max(0.5);
                        let value = nice_step(((hi - lo) as f64) / target_div).clamp(100.0, 5000.0);
                        auto_vdivs.update_value(|values| values[pin] = value);
                        value
                    } else {
                        auto_vdivs.get_value()[pin]
                    };
                    let vdiv = views[pin].vdiv_mv.unwrap_or(auto_vdiv).clamp(100.0, 5000.0);
                    if (effective_vdivs.get_untracked()[pin] - vdiv).abs() > 0.01 {
                        effective_vdivs.update(|values| values[pin] = vdiv);
                    }
                    let y = |mv: f32| ground - (mv as f64 / vdiv) * px_per_div;
                    let zero_y = y(0.0);
                    if zero_y > plot_top && zero_y < height {
                        ctx.set_stroke_style_str("#24303c");
                        ctx.begin_path();
                        ctx.move_to(TAG_W, zero_y);
                        ctx.line_to(width, zero_y);
                        ctx.stroke();
                    }
                    ctx.set_stroke_style_str(meta.color);
                    ctx.set_line_width(if is_sel { 2.6 } else { 1.3 });
                    ctx.save();
                    ctx.begin_path();
                    ctx.rect(TAG_W, plot_top, width - TAG_W, plot_h);
                    ctx.clip();
                    ctx.begin_path();
                    let a_rate = cap.analog.as_ref().unwrap().sample_rate_hz as f64;
                    let step_px = ((b - a) as f64 / (width - TAG_W)).max(1.0) as usize;
                    let mut i = a;
                    let mut started = false;
                    while i < b {
                        let t = analog_origin_us + (i as f64) / a_rate * 1_000_000.0 + skew as f64;
                        let x = time_to_x(t);
                        let yy = y(samples[i]);
                        if !started {
                            ctx.move_to(x, yy);
                            started = true;
                        } else {
                            ctx.line_to(x, yy);
                        }
                        i += step_px.max(1);
                    }
                    if started {
                        if is_sel {
                            ctx.set_global_alpha(0.12);
                            ctx.set_line_width(13.0);
                            ctx.stroke();
                            ctx.set_global_alpha(0.2);
                            ctx.set_line_width(7.0);
                            ctx.stroke();
                            ctx.set_global_alpha(1.0);
                            ctx.set_line_width(2.6);
                        }
                        ctx.stroke();
                    }
                    ctx.restore();
                    ctx.set_fill_style_str(meta.color);
                    ctx.set_font("9.5px 'IBM Plex Mono', ui-monospace, monospace");
                    ctx.set_text_align("left");
                    let _ = ctx.fill_text(&format_vdiv(vdiv), 5.0, y_ground + 20.0);
                }
            }

            // Digital channels overlay the same plot; no row backgrounds.
            if !digital_pins.is_empty() {
                for &pin in &digital_pins {
                    let di = active_pins.iter().position(|&p| p == pin).unwrap_or(0);
                    let meta = CHANNELS[pin];
                    let is_sel = selected_pin == Some(pin);
                    let default_y = plot_top + (di as f64 + 0.5) * band_h;
                    let y = (default_y + views[pin].offset_div * px_per_div)
                        .clamp(plot_top + 10.0, height - 8.0);
                    let gain = views[pin].digital_gain.clamp(0.25, 4.0);
                    let amp = (band_h * 0.11 * gain).clamp(2.0, band_h * 0.45);
                    let y_hi = y - amp;
                    let y_lo = y + amp;
                    let mode = render_mode(pin);

                    if is_sel {
                        ctx.set_fill_style_str("rgba(45, 212, 191, 0.18)");
                        ctx.fill_rect(2.0, y - 12.0, TAG_W - 5.0, 24.0);
                        ctx.set_shadow_color("#2dd4bf");
                        ctx.set_shadow_blur(6.0);
                        ctx.set_stroke_style_str("#2dd4bf");
                        ctx.set_line_width(1.0);
                        ctx.stroke_rect(2.5, y - 11.5, TAG_W - 6.0, 23.0);
                        ctx.set_shadow_blur(0.0);
                        ctx.set_shadow_color("rgba(0,0,0,0)");
                    } else {
                        ctx.set_fill_style_str("rgba(12, 16, 21, 0.92)");
                        ctx.fill_rect(3.0, y - 11.0, TAG_W - 6.0, 22.0);
                    }
                    ctx.set_fill_style_str(meta.color);
                    ctx.set_font("10px 'IBM Plex Mono', ui-monospace, monospace");
                    ctx.set_text_align("left");
                    let mode_text = mode.label();
                    let uart = meta.uart.map(|u| format!(" {u}")).unwrap_or_default();
                    let _ =
                        ctx.fill_text(&format!("{} {mode_text}{uart}", meta.label), 5.0, y - 2.0);
                    ctx.set_fill_style_str("#7d8796");
                    let _ = ctx.fill_text(&format!("{} ↕", format_gain(gain)), 5.0, y + 9.0);
                    hits.push((pin, y - 12.0, y + 12.0));

                    // Step waveform. At low zoom, draw per-pixel min/max.
                    let px_per_sample = (width - TAG_W) / (v.span_us / 1_000_000.0 * rate);
                    ctx.save();
                    ctx.begin_path();
                    ctx.rect(TAG_W, plot_top, width - TAG_W, plot_h);
                    ctx.clip();
                    ctx.set_stroke_style_str(meta.color);
                    ctx.set_line_width(if is_sel { 2.3 } else { 1.2 });
                    if px_per_sample >= 1.0 {
                        let i0 = x_to_sample(TAG_W).floor().max(0.0) as usize;
                        let i1 = x_to_sample(width).ceil().min(total as f64) as usize;
                        let i1 = i1.max(i0 + 1).min(total);
                        if i0 < total && i1 > i0 {
                            ctx.begin_path();
                            let mut prev = (cap.samples[i0] >> pin) & 1 != 0;
                            ctx.move_to(time_to_x(sample_time(i0)), if prev { y_hi } else { y_lo });
                            for i in (i0 + 1)..i1 {
                                let bit = (cap.samples[i] >> pin) & 1 != 0;
                                if bit != prev {
                                    let x = time_to_x(sample_time(i));
                                    ctx.line_to(x, if prev { y_hi } else { y_lo });
                                    ctx.line_to(x, if bit { y_hi } else { y_lo });
                                    prev = bit;
                                }
                            }
                            ctx.line_to(
                                time_to_x(sample_time(i1 - 1)),
                                if prev { y_hi } else { y_lo },
                            );
                            if is_sel {
                                ctx.set_global_alpha(0.12);
                                ctx.set_line_width(13.0);
                                ctx.stroke();
                                ctx.set_global_alpha(0.2);
                                ctx.set_line_width(7.0);
                                ctx.stroke();
                                ctx.set_global_alpha(1.0);
                                ctx.set_line_width(2.3);
                            }
                            ctx.stroke();
                        }
                    } else {
                        // One path for all pixel columns; the selected trace is
                        // stroked with two translucent halo passes, then crisp.
                        ctx.begin_path();
                        for x in TAG_W as usize..width as usize {
                            let t0 = x_to_time(x as f64);
                            let t1 = x_to_time((x + 1) as f64);
                            let a = (trig + t0 / 1_000_000.0 * rate).floor().max(0.0) as usize;
                            let b = (trig + t1 / 1_000_000.0 * rate).ceil().max(0.0) as usize;
                            let b = b.min(total);
                            if a >= b {
                                continue;
                            }
                            let mut any_hi = false;
                            let mut any_lo = false;
                            for &s in &cap.samples[a..b] {
                                if (s >> pin) & 1 != 0 {
                                    any_hi = true;
                                } else {
                                    any_lo = true;
                                }
                            }
                            let lx = x as f64;
                            let (top, bottom) = if any_hi && any_lo {
                                (y_hi, y_lo)
                            } else {
                                let yv = if any_hi { y_hi } else { y_lo };
                                (yv - 0.75, yv + 0.75)
                            };
                            ctx.move_to(lx, top);
                            ctx.line_to(lx, bottom);
                        }
                        if is_sel {
                            ctx.set_global_alpha(0.12);
                            ctx.set_line_width(13.0);
                            ctx.stroke();
                            ctx.set_global_alpha(0.2);
                            ctx.set_line_width(7.0);
                            ctx.stroke();
                            ctx.set_global_alpha(1.0);
                            ctx.set_line_width(2.3);
                        }
                        ctx.stroke();
                    }

                    // Decoder bubbles for this pin.
                    for frame in &frames {
                        if frame.channel != pin {
                            continue;
                        }
                        let t0 = (frame.start_sample as f64 - trig) / rate * 1_000_000.0;
                        let t1 = (frame.end_sample as f64 - trig) / rate * 1_000_000.0;
                        let x0 = time_to_x(t0);
                        let x1 = time_to_x(t1).max(x0 + 2.0);
                        let bx0 = x0.max(TAG_W);
                        let bx1 = x1.min(width);
                        if bx1 <= bx0 {
                            continue;
                        }
                        let bh = (band_h * 0.16).clamp(8.0, 13.0);
                        let by = y + amp + 1.0;
                        let is_sel = sel == Some(frame.id);
                        ctx.set_fill_style_str(if is_sel {
                            "rgba(88,166,255,0.5)"
                        } else {
                            "rgba(57,197,207,0.26)"
                        });
                        ctx.fill_rect(bx0, by, bx1 - bx0, bh);
                        if bx1 - bx0 > 34.0 {
                            ctx.set_fill_style_str("#c5f7fa");
                            ctx.set_font("9px 'IBM Plex Mono', ui-monospace, monospace");
                            let _ = ctx.fill_text(&frame.label, bx0 + 2.0, by + bh / 2.0);
                        }
                    }
                    ctx.restore();
                }
            }

            // Trigger line across the plot. Amber = triggered, yellow = auto
            // timeout, gray = free run.
            let tx = time_to_x(0.0).round() + 0.5;
            if tx >= TAG_W && tx <= width {
                ctx.set_stroke_style_str(if cap.auto_triggered {
                    "#d29922"
                } else if cap.triggered {
                    "#f0883e"
                } else {
                    "#5a6472"
                });
                ctx.set_line_width(1.25);
                ctx.begin_path();
                ctx.move_to(tx, ruler_h);
                ctx.line_to(tx, height);
                ctx.stroke();
            }

            // Cursor / hover
            let active = cursor.or(mouse);
            if let Some(t) = active {
                let x = time_to_x(t).round() + 0.5;
                if x >= TAG_W {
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
                }
                let s = x_to_sample(x).round().max(0.0) as usize;
                let bits = cap
                    .samples
                    .get(s.min(total.saturating_sub(1)))
                    .copied()
                    .unwrap_or(0);
                let mut txt = format!("t = {}  bits = {:08b}", format_time_us(t), bits);
                if let Some(a) = cap.analog.as_ref() {
                    for ch in &a.channels {
                        let idx = (t - analog_origin_us) / 1_000_000.0 * a.sample_rate_hz as f64;
                        if idx >= 0.0 && (idx as usize) < ch.samples_mv.len() {
                            txt.push_str(&format!(
                                "  D{}={:.0}mV",
                                ch.pin, ch.samples_mv[idx as usize]
                            ));
                        }
                    }
                }
                ctx.set_fill_style_str("#c9d1d9");
                ctx.set_font("10px 'IBM Plex Mono', ui-monospace, monospace");
                ctx.set_text_align("left");
                let _ = ctx.fill_text(&txt, TAG_W + 6.0, height - 6.0);
            }

            if let Some(tb) = cap.timebase.as_ref() {
                let mut badge = format!(
                    "DIG {} · ADC {} /ch",
                    format_frequency(tb.digital_rate_hz as f64),
                    format_frequency(tb.adc_channel_rate_hz as f64)
                );
                if let Some(analog) = cap.analog.as_ref() {
                    if let Some(ch) = analog.channels.first() {
                        let span = ch.samples_mv.len() as f64 / analog.sample_rate_hz.max(1) as f64;
                        badge.push_str(&format!(" · ADC win {}", format_duration(span)));
                    }
                }
                if tb.flags & BENCH_FLAG_ADC_OVERRUN != 0 {
                    badge.push_str(" · ADC OVERRUN");
                } else if tb.flags & BENCH_FLAG_ADC_CLIP != 0 {
                    badge.push_str(" · ADC CLIP");
                } else if tb.flags & BENCH_FLAG_SELFTEST != 0 {
                    badge.push_str(" · SELF-TEST");
                } else if tb.flags & BENCH_FLAG_GEN_ON != 0 {
                    badge.push_str(" · OUTPUTS");
                }
                if cap.auto_triggered {
                    badge.push_str(" · AUTO TRIG");
                } else if cap.triggered {
                    badge.push_str(" · TRIGGERED");
                }
                ctx.set_fill_style_str("#8b949e");
                ctx.set_font("10px 'IBM Plex Mono', ui-monospace, monospace");
                ctx.set_text_align("right");
                let _ = ctx.fill_text(&badge, width - 6.0, height - 6.0);
            }

            // Selected frame outline
            if let Some(id) = sel {
                if let Some(frame) = frames.iter().find(|f| f.id == id) {
                    let t0 = (frame.start_sample as f64 - trig) / rate * 1_000_000.0;
                    let t1 = (frame.end_sample as f64 - trig) / rate * 1_000_000.0;
                    let x0 = time_to_x(t0).max(TAG_W);
                    let x1 = time_to_x(t1).max(x0 + 2.0).min(width);
                    let pin = frame.channel.min(7);
                    if x1 > x0 {
                        if let Some(idx) = active_pins.iter().position(|&p| p == pin) {
                            let mode = mode_of(&setup, pin);
                            if matches!(mode, ChannelMode::DigitalIn | ChannelMode::DigitalOut) {
                                let default_y = plot_top + (idx as f64 + 0.5) * band_h;
                                let y = (default_y + views[pin].offset_div * px_per_div)
                                    .clamp(plot_top + 10.0, height - 8.0);
                                let gain = views[pin].digital_gain.clamp(0.25, 4.0);
                                let amp = (band_h * 0.11 * gain).clamp(2.0, band_h * 0.45);
                                let bh = (band_h * 0.16).clamp(8.0, 13.0);
                                ctx.set_stroke_style_str("#58a6ff");
                                ctx.stroke_rect(x0 - 1.0, y + amp, (x1 - x0) + 2.0, bh + 2.0);
                            }
                        }
                    }
                }
            }
        } else {
            ctx.set_fill_style_str("#7d8796");
            ctx.set_font("13px 'IBM Plex Mono', ui-monospace, monospace");
            ctx.set_text_align("center");
            let msg = if capturing.get_untracked() {
                "Capturing / waiting for trigger…"
            } else {
                "Configure channels, connect USB, then Capture"
            };
            let _ = ctx.fill_text(msg, TAG_W + (width - TAG_W) / 2.0, height / 2.0);
        }

        tag_hits.set_value(hits);
    };

    Effect::new(move |_| {
        let _ = capture.get();
        let _ = view.get();
        let _ = cursor_us.get();
        let _ = show_cursors.get();
        let _ = mouse_us.get();
        let _ = decoded_frames.get();
        let _ = channel_labels.get();
        let _ = selected_frame_id.get();
        let _ = channel_setup.get();
        let _ = channel_views.get();
        let _ = selected_channel.get();
        draw();
    });

    let canvas_ref2 = canvas_ref;
    let on_pointer_down = move |ev: web_sys::PointerEvent| {
        let Some(canvas) = canvas_ref2.get_untracked() else {
            return;
        };
        let rect = canvas.get_bounding_client_rect();
        let x = ev.client_x() as f64 - rect.left();
        let y = ev.client_y() as f64 - rect.top();
        if x < TAG_W {
            if let Some((pin, y0, y1)) = tag_hits
                .get_value()
                .into_iter()
                .rev()
                .find(|(_, y0, y1)| y >= *y0 && y <= *y1)
            {
                let _ = (y0, y1);
                let _ = canvas.set_pointer_capture(ev.pointer_id());
                selected_channel.set(Some(pin));
                channel_drag.set_value(Some((
                    pin,
                    y,
                    channel_views.get_untracked()[pin].offset_div,
                )));
                return;
            }
        }
        let _ = canvas.set_pointer_capture(ev.pointer_id());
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
        let rect = canvas_ref
            .get_untracked()
            .map(|c| c.get_bounding_client_rect());
        let (x, y, width, height) = match rect {
            Some(r) => (
                ev.client_x() as f64 - r.left(),
                ev.client_y() as f64 - r.top(),
                r.width(),
                r.height(),
            ),
            None => return,
        };
        let v = view.get_untracked();
        mouse_us.set(Some(
            v.start_us + ((x - TAG_W) / (width - TAG_W).max(1.0)) * v.span_us,
        ));
        if let Some((pin, y0, start)) = channel_drag.get_value() {
            let px_per_div = ((height - RULER_H).max(80.0)) / 8.0;
            let next = shift_offset(start, (y - y0) / px_per_div);
            channel_views.update(|views| views[pin].offset_div = next);
            return;
        }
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
            let delta_us = -(dx / (width - TAG_W).max(1.0)) * v.span_us;
            view.set(View {
                start_us: s0 + delta_us,
                span_us: v.span_us,
            });
        }
    };

    let on_pointer_up = move |ev: web_sys::PointerEvent| {
        let was_dragging = channel_drag.get_value().is_some();
        channel_drag.set_value(None);
        pointers.update_value(|m| {
            m.remove(&ev.pointer_id());
        });
        if pointers.get_value().is_empty() {
            drag_start.set_value(None);
            pinch_start.set_value(None);
        }
        if was_dragging {
            on_views_changed.run(());
        }
    };

    let on_wheel = move |ev: web_sys::WheelEvent| {
        ev.prevent_default();
        let Some(rect) = canvas_ref
            .get_untracked()
            .map(|c| c.get_bounding_client_rect())
        else {
            return;
        };
        let width = rect.width();
        let x = ev.client_x() as f64 - rect.left();
        let y = ev.client_y() as f64 - rect.top();
        if x < TAG_W {
            if let Some((pin, _, _)) = tag_hits
                .get_value()
                .into_iter()
                .rev()
                .find(|(_, y0, y1)| y >= *y0 && y <= *y1)
            {
                let direction = if ev.delta_y() > 0.0 { 1 } else { -1 };
                match mode_of(&channel_setup.get_untracked(), pin) {
                    ChannelMode::Analog => {
                        let current = channel_views.get_untracked()[pin]
                            .vdiv_mv
                            .or_else(|| Some(auto_vdivs.get_value()[pin]));
                        channel_views.update(|views| {
                            views[pin].vdiv_mv = step_vdiv(current, direction);
                        });
                        on_views_changed.run(());
                        return;
                    }
                    ChannelMode::DigitalIn | ChannelMode::DigitalOut => {
                        channel_views.update(|views| {
                            views[pin].digital_gain =
                                step_digital_gain(views[pin].digital_gain, direction);
                        });
                        on_views_changed.run(());
                        return;
                    }
                    ChannelMode::Off => {}
                }
            }
        }
        let v = view.get_untracked();
        let anchor = v.start_us + ((x - TAG_W) / (width - TAG_W).max(1.0)) * v.span_us;
        let factor = if ev.delta_y() > 0.0 { 1.18 } else { 1.0 / 1.18 };
        let new_span = (v.span_us * factor).clamp(10.0, 60_000_000.0);
        let frac = (anchor - v.start_us) / v.span_us;
        view.set(View {
            start_us: anchor - frac * new_span,
            span_us: new_span,
        });
    };

    let on_click = move |ev: web_sys::MouseEvent| {
        let Some(rect) = canvas_ref
            .get_untracked()
            .map(|c| c.get_bounding_client_rect())
        else {
            return;
        };
        let width = rect.width();
        let x = ev.client_x() as f64 - rect.left();
        if x < TAG_W {
            return;
        }
        let v = view.get_untracked();
        let t = v.start_us + ((x - TAG_W) / (width - TAG_W).max(1.0)) * v.span_us;
        cursor_us.set(Some(t));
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
