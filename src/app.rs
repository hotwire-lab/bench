use hotwire_core::protocol::{FrameRule, ToolId};
use hotwire_core::ui::{FirmwareMismatchModal, HotWireTheme};
use hotwire_core::{use_hotwire_session, SessionConfig};
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

use crate::components::bench_canvas::{BenchCanvas, WaveformCommand};
use crate::components::bottom_drawer::BottomDrawer;
use crate::components::channel_inspector::ChannelInspector;
use crate::components::channel_panel::ChannelPanel;
use crate::components::top_toolbar::{CaptureConfig, TopToolbar};
use crate::protocol::codec::{
    build_bench_apply_cmd, build_bench_ch_cfg_cmd, build_bench_selftest_cmd,
    build_bench_trig_level_cmd, build_la_abort_cmd, build_la_capture_cmd, build_release_all_cmd,
    decode_response_payload,
};
use crate::protocol::decoders::{
    decode_protocol, export_capture_to_csv, export_capture_to_vcd, DecodedFrameAnnotation,
    DecoderConfig, DecoderKind,
};
use hotwire_core::protocol::FrameDemuxer;
use hotwire_core::web::download_text_file;

use crate::protocol::time_format::format_frequency;
use crate::protocol::types::{
    bench_default_channels, BoardCapabilities, CaptureDataFrame, ChannelMode, ChannelSetup,
    DecodedPacket, StatusTelemetry, MAX_FRAME_PAYLOAD_LEN, RATE_PRESETS, TYPE_BENCH_CAPTURE_DATA,
    TYPE_LA_CAPTURE_DATA, TYPE_STATUS_TELEMETRY,
};
use crate::transport::serial::create_logic_transport;
use crate::view::{sanitize_view, ChannelView};

const CHANNEL_LABELS_STORAGE_KEY: &str = "hotwire.channelLabels.v1";
const CHANNEL_VIEWS_STORAGE_KEY: &str = "hotwire.channelViews.v1";

fn load_channel_views() -> [ChannelView; 8] {
    let mut out = [ChannelView::default(); 8];
    let Some(raw) = hotwire_core::web::local_storage_get(CHANNEL_VIEWS_STORAGE_KEY) else {
        return out;
    };
    let Ok(parsed) = serde_json::from_str::<Vec<ChannelView>>(&raw) else {
        return out;
    };
    if parsed.len() != 8 {
        return out;
    }
    for (slot, mut view) in out.iter_mut().zip(parsed) {
        sanitize_view(&mut view);
        *slot = view;
    }
    out
}

fn save_channel_views(views: &[ChannelView; 8]) {
    if let Ok(json) = serde_json::to_string(views) {
        hotwire_core::web::local_storage_set(CHANNEL_VIEWS_STORAGE_KEY, &json);
    }
}

fn load_channel_labels() -> [String; 8] {
    let empty: [String; 8] = Default::default();
    let Some(raw) = hotwire_core::web::local_storage_get(CHANNEL_LABELS_STORAGE_KEY) else {
        return empty;
    };
    if let Ok(parsed) = serde_json::from_str::<Vec<String>>(&raw) {
        if parsed.len() == 8 {
            let mut out: [String; 8] = Default::default();
            for (i, s) in parsed.into_iter().enumerate() {
                out[i] = s.chars().take(14).collect();
            }
            return out;
        }
    }
    empty
}

#[component]
pub fn App() -> impl IntoView {
    let serial_transport = StoredValue::new_local(create_logic_transport());

    let board_caps = RwSignal::new(None::<BoardCapabilities>);
    let drawer_open = RwSignal::new(false);
    let telemetry = RwSignal::new(StatusTelemetry::default());
    let channel_labels = RwSignal::new(load_channel_labels());
    let decoder_config = RwSignal::new(DecoderConfig {
        kind: DecoderKind::Uart,
        uart: crate::protocol::decoders::UartConfig {
            rx_ch: 7,
            baud: 115_200,
            invert: false,
        },
        ..Default::default()
    });
    let selected_frame_id = RwSignal::new(None::<u32>);
    let capture_config = RwSignal::new(CaptureConfig::default());
    let capture = RwSignal::new(None::<CaptureDataFrame>);
    let capturing = RwSignal::new(false);
    let continuous = RwSignal::new(false);
    let channel_setup = RwSignal::new(bench_default_channels());
    let channel_views = RwSignal::new(load_channel_views());
    let effective_vdivs = RwSignal::new([1000.0f64; 8]);
    let persist_views = Callback::new(move |_| {
        save_channel_views(&channel_views.get_untracked());
    });
    let selected_channel = RwSignal::new(Some(0usize));
    let channel_panel_open = RwSignal::new(false);
    let self_test = RwSignal::new(false);

    // Align the visible channel roles with a capture's mode mask. This keeps
    // loaded captures and captures taken before a mode change coherent; it
    // does not reconfigure the connected board.
    let apply_capture_modes = move |cap: &CaptureDataFrame| {
        let Some(tb) = cap.timebase.as_ref() else {
            return;
        };
        let mut changed = false;
        channel_setup.update(|setup| {
            for (pin, cfg) in setup.iter_mut().enumerate() {
                let mode = ChannelMode::from_u8(((tb.mode_mask >> (pin * 2)) & 0x3) as u8);
                if cfg.mode != mode {
                    cfg.mode = mode;
                    changed = true;
                }
            }
        });
        if !changed {
            return;
        }
        let setup = channel_setup.get_untracked();
        if let Some(selected) = selected_channel.get_untracked() {
            if setup.get(selected).map(|c| c.mode) == Some(ChannelMode::Off) {
                selected_channel.set(setup.iter().position(|c| c.mode.is_visible()));
            }
        }
        if let Some(trigger) = capture_config.get_untracked().trigger_channel {
            let valid = setup
                .get(trigger as usize)
                .map(|cfg| cfg.mode.is_visible())
                .unwrap_or(false);
            if !valid {
                let fallback = setup
                    .iter()
                    .position(|cfg| cfg.mode.is_visible())
                    .map(|pin| pin as u8);
                capture_config.update(|cfg| cfg.trigger_channel = fallback);
            }
        }
    };

    let waveform_cmd = RwSignal::new(None::<(u64, WaveformCommand)>);
    let cmd_seq = StoredValue::new(0u64);
    let send_waveform_cmd = move |cmd: WaveformCommand| {
        let next = cmd_seq.get_value().wrapping_add(1);
        cmd_seq.set_value(next);
        waveform_cmd.set(Some((next, cmd)));
    };

    let continuous_timer = StoredValue::new(None::<i32>);
    let capture_watchdog = StoredValue::new(None::<i32>);
    let abort_watchdog = StoredValue::new(None::<i32>);

    let clear_watchdogs = move || {
        if let Some(w) = web_sys::window() {
            if let Some(id) = capture_watchdog.get_value() {
                w.clear_timeout_with_handle(id);
                capture_watchdog.set_value(None);
            }
            if let Some(id) = abort_watchdog.get_value() {
                w.clear_timeout_with_handle(id);
                abort_watchdog.set_value(None);
            }
        }
    };

    let clear_continuous_timer = move || {
        if let Some(id) = continuous_timer.get_value() {
            if let Some(w) = web_sys::window() {
                w.clear_timeout_with_handle(id);
            }
            continuous_timer.set_value(None);
        }
    };

    let trigger_capture = move || {
        if !serial_transport.with_value(|t| t.snapshot().status.is_active()) {
            return;
        }
        let cfg = capture_config.get_untracked();
        capturing.set(true);

        if let Some(w) = web_sys::window() {
            if let Some(id) = capture_watchdog.get_value() {
                w.clear_timeout_with_handle(id);
            }
            let rate_hz = RATE_PRESETS
                .get(cfg.rate_id as usize)
                .map(|r| r.hz)
                .unwrap_or(1_000_000) as f64;
            let timeout_ms =
                (((cfg.blocks_kb as f64 * 1024.0) / rate_hz) * 1000.0).ceil() as i32 + 6500;
            let cb = Closure::once_into_js(move || {
                capture_watchdog.set_value(None);
                capturing.set(false);
                continuous.set(false);
            });
            if let Ok(id) = w.set_timeout_with_callback_and_timeout_and_arguments_0(
                cb.as_ref().unchecked_ref(),
                timeout_ms,
            ) {
                capture_watchdog.set_value(Some(id));
            }
        }

        let trigger_mode = cfg.trigger_channel.and_then(|ch| {
            channel_setup
                .get_untracked()
                .get(ch as usize)
                .map(|channel| channel.mode)
        });
        let analog_trigger = trigger_mode == Some(ChannelMode::Analog);
        if analog_trigger {
            let level_cmd = build_bench_trig_level_cmd(cfg.analog_trigger_mv);
            serial_transport.with_value(|t| t.send_bytes(&level_cmd));
        }

        let cmd = build_la_capture_cmd(
            cfg.rate_id,
            cfg.trigger_channel,
            cfg.edge,
            cfg.pre_trigger,
            cfg.blocks_kb,
            analog_trigger,
        );
        serial_transport.with_value(|t| t.send_bytes(&cmd));
    };

    let abort_capture = move || {
        continuous.set(false);
        clear_continuous_timer();
        if capturing.get_untracked() {
            let cmd = build_la_abort_cmd();
            serial_transport.with_value(|t| t.send_bytes(&cmd));
            if let Some(w) = web_sys::window() {
                if let Some(id) = abort_watchdog.get_value() {
                    w.clear_timeout_with_handle(id);
                }
                let cb = Closure::once_into_js(move || {
                    abort_watchdog.set_value(None);
                    capturing.set(false);
                });
                if let Ok(id) = w.set_timeout_with_callback_and_timeout_and_arguments_0(
                    cb.as_ref().unchecked_ref(),
                    350,
                ) {
                    abort_watchdog.set_value(Some(id));
                }
            }
        }
    };

    let session = use_hotwire_session(
        serial_transport.with_value(|t| t.clone()),
        SessionConfig::new(
            ToolId::Bench,
            vec![
                FrameRule::new(TYPE_STATUS_TELEMETRY, 4, 4),
                FrameRule::new(TYPE_LA_CAPTURE_DATA, 8, 32776),
                FrameRule::new(TYPE_BENCH_CAPTURE_DATA, 66, MAX_FRAME_PAYLOAD_LEN),
            ],
        ),
        move |id, _is_usb| {
            drawer_open.set(false);
            board_caps.set(Some(BoardCapabilities::from_identity(id)));
            let setup = channel_setup.get_untracked();
            for (pin, cfg) in setup.iter().enumerate() {
                let cmd = build_bench_ch_cfg_cmd(pin as u8, cfg.mode, cfg.out_code, cfg.out_duty);
                serial_transport.with_value(|t| t.send_bytes(&cmd));
            }
            let cmd = build_bench_apply_cmd();
            serial_transport.with_value(|t| t.send_bytes(&cmd));
        },
        move || {
            capturing.set(false);
            continuous.set(false);
            clear_watchdogs();
            clear_continuous_timer();
            board_caps.set(None);
            telemetry.set(StatusTelemetry::default());
        },
        move |frame_type, payload| {
            let Some(packet) = decode_response_payload(frame_type, payload) else {
                return;
            };
            match packet {
                DecodedPacket::StatusTelemetry(tel) => {
                    if telemetry.get_untracked() != tel {
                        telemetry.set(tel);
                    }
                }
                DecodedPacket::BoardCapabilities(_, _) => {
                    // Capabilities are intercepted by the shared session.
                }
                DecodedPacket::LaCaptureData(cap) => {
                    clear_watchdogs();
                    capture.set(Some(cap));
                    selected_frame_id.set(None);
                    capturing.set(false);
                    if continuous.get_untracked()
                        && serial_transport.with_value(|t| t.snapshot().status.is_active())
                    {
                        clear_continuous_timer();
                        if let Some(w) = web_sys::window() {
                            let cb = Closure::once_into_js(move || {
                                continuous_timer.set_value(None);
                                trigger_capture();
                            });
                            if let Ok(id) = w.set_timeout_with_callback_and_timeout_and_arguments_0(
                                cb.as_ref().unchecked_ref(),
                                80,
                            ) {
                                continuous_timer.set_value(Some(id));
                            }
                        }
                    }
                }
            }
        },
        |_| {},
    );
    let transport = session.transport;
    let identity = session.identity;
    let mismatch = session.mismatch;
    let flasher_mismatch = session.flasher_mismatch;

    // Global keyboard shortcuts
    Effect::new(move |_| {
        let cb =
            Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |ev: web_sys::KeyboardEvent| {
                if let Some(target) = ev
                    .target()
                    .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
                {
                    let tag = target.tag_name();
                    if matches!(tag.as_str(), "INPUT" | "SELECT" | "TEXTAREA")
                        || target.is_content_editable()
                    {
                        return;
                    }
                }

                let code = ev.code();
                let key = ev.key();
                if code == "Space" {
                    if !transport.get_untracked().status.is_active() {
                        return;
                    }
                    ev.prevent_default();
                    if capturing.get_untracked() || continuous.get_untracked() {
                        abort_capture();
                    } else {
                        trigger_capture();
                    }
                } else if key == "+" || key == "=" {
                    ev.prevent_default();
                    send_waveform_cmd(WaveformCommand::ZoomIn);
                } else if key == "-" || key == "_" {
                    ev.prevent_default();
                    send_waveform_cmd(WaveformCommand::ZoomOut);
                } else if key == "ArrowLeft" {
                    ev.prevent_default();
                    send_waveform_cmd(WaveformCommand::PanByFraction(-0.2));
                } else if key == "ArrowRight" {
                    ev.prevent_default();
                    send_waveform_cmd(WaveformCommand::PanByFraction(0.2));
                } else if key == "f" || key == "F" {
                    send_waveform_cmd(WaveformCommand::FitAll);
                } else if key == "t" || key == "T" {
                    send_waveform_cmd(WaveformCommand::JumpToTrigger);
                } else if key == "c" || key == "C" {
                    send_waveform_cmd(WaveformCommand::ToggleCursors);
                }
            });

        if let Some(win) = web_sys::window() {
            let _ = win.add_event_listener_with_callback("keydown", cb.as_ref().unchecked_ref());
        }
        cb.forget();
    });

    let decoded_frames = Memo::new(move |_| {
        let cfg = decoder_config.get();
        if cfg.kind == DecoderKind::None {
            return Vec::new();
        }
        let Some(cap) = capture.get() else {
            return Vec::new();
        };
        decode_protocol(&cap.samples, cap.sample_rate_hz, cfg)
    });

    let has_active_outputs = Signal::derive(move || {
        let t = telemetry.get();
        t.force_enable_mask != 0 || t.contention_mask != 0
    });
    let has_capture = Signal::derive(move || capture.get().is_some());

    let on_connect = Callback::new(move |_| serial_transport.with_value(|t| t.connect_usb()));
    let on_start_demo = Callback::new(move |_| serial_transport.with_value(|t| t.start_demo()));
    let on_toggle_drawer = Callback::new(move |_| drawer_open.update(|v| *v = !*v));
    let on_close_drawer = Callback::new(move |_| drawer_open.set(false));
    let on_open_flasher_from_mismatch = Callback::new(move |_| {
        mismatch.set(None);
        drawer_open.set(true);
    });
    let on_disconnect = Callback::new(move |_| {
        if capturing.get_untracked() {
            let cmd = build_la_abort_cmd();
            serial_transport.with_value(|t| t.send_bytes(&cmd));
        }
        continuous.set(false);
        capturing.set(false);
        self_test.set(false);
        channel_panel_open.set(false);
        clear_watchdogs();
        clear_continuous_timer();
        telemetry.set(StatusTelemetry::default());
        serial_transport.with_value(|t| t.disconnect());
    });
    let on_release_all = Callback::new(move |_| {
        let cmd = build_release_all_cmd();
        serial_transport.with_value(|t| t.send_bytes(&cmd));
    });
    let on_capture = Callback::new(move |_| trigger_capture());
    let on_abort = Callback::new(move |_| abort_capture());
    let on_toggle_continuous = Callback::new(move |_| {
        let next = !continuous.get_untracked();
        continuous.set(next);
        if !next {
            clear_continuous_timer();
        } else if !capturing.get_untracked() {
            trigger_capture();
        }
    });
    let on_decoder_change = Callback::new(move |next: DecoderConfig| {
        selected_frame_id.set(None);
        decoder_config.set(next);
    });
    let on_export_csv = Callback::new(move |_| {
        if let Some(cap) = capture.get_untracked() {
            let labels = channel_labels.get_untracked();
            let csv = export_capture_to_csv(&cap, &labels);
            download_text_file("hotwire_capture.csv", &csv, "text/csv;charset=utf-8");
        }
    });
    let on_export_vcd = Callback::new(move |_| {
        if let Some(cap) = capture.get_untracked() {
            let labels = channel_labels.get_untracked();
            let vcd = export_capture_to_vcd(&cap, &labels);
            download_text_file("hotwire_capture.vcd", &vcd, "text/plain;charset=utf-8");
        }
    });
    let on_select_frame = Callback::new(move |frame: DecodedFrameAnnotation| {
        selected_frame_id.set(Some(frame.id));
        selected_channel.set(Some(frame.channel.min(7)));
        send_waveform_cmd(WaveformCommand::FocusSampleRange {
            start: frame.start_sample,
            end: frame.end_sample,
        });
    });
    let apply_channels = Callback::new(move |_| {
        let setup = channel_setup.get_untracked();
        for (pin, cfg) in setup.iter().enumerate() {
            let cmd = build_bench_ch_cfg_cmd(pin as u8, cfg.mode, cfg.out_code, cfg.out_duty);
            serial_transport.with_value(|t| t.send_bytes(&cmd));
        }
        let cmd = build_bench_apply_cmd();
        serial_transport.with_value(|t| t.send_bytes(&cmd));
    });
    let on_channel_change = Callback::new(move |(pin, next): (usize, ChannelSetup)| {
        if capturing.get_untracked() {
            let cmd = build_la_abort_cmd();
            serial_transport.with_value(|t| t.send_bytes(&cmd));
            capturing.set(false);
        }
        let prev_mode = channel_setup.get_untracked()[pin].mode;
        channel_setup.update(|setup| setup[pin] = next);
        if prev_mode != next.mode {
            channel_views.update(|views| views[pin].vdiv_mv = None);
        }
        if next.mode == ChannelMode::Off && selected_channel.get_untracked() == Some(pin) {
            let first = channel_setup
                .get_untracked()
                .iter()
                .position(|c| c.mode.is_visible());
            selected_channel.set(first);
        }

        // Applying a channel config disables the firmware self-test. Reflect
        // that in the UI instead of leaving a stale active button.
        if self_test.get_untracked() {
            self_test.set(false);
        }

        // Off pins have no trigger source. If the current source becomes
        // invalid, fall back to the first AD/DI/DO pin or Free Run.
        let setup = channel_setup.get_untracked();
        if let Some(trigger) = capture_config.get_untracked().trigger_channel {
            let valid = setup
                .get(trigger as usize)
                .map(|cfg| {
                    matches!(
                        cfg.mode,
                        ChannelMode::Analog | ChannelMode::DigitalIn | ChannelMode::DigitalOut
                    )
                })
                .unwrap_or(false);
            if !valid {
                let fallback = setup
                    .iter()
                    .position(|cfg| {
                        matches!(
                            cfg.mode,
                            ChannelMode::Analog | ChannelMode::DigitalIn | ChannelMode::DigitalOut
                        )
                    })
                    .map(|pin| pin as u8);
                capture_config.update(|cfg| cfg.trigger_channel = fallback);
            }
        }

        persist_views.run(());
        apply_channels.run(());
    });
    let on_selftest = Callback::new(move |_| {
        let next = !self_test.get_untracked();
        self_test.set(next);
        let cmd = build_bench_selftest_cmd(next);
        serial_transport.with_value(|t| t.send_bytes(&cmd));
    });
    let on_load_capture = Callback::new(move |_| {
        wasm_bindgen_futures::spawn_local(async move {
            let Some(win) = web_sys::window() else { return };
            let url = format!("./last_capture.bin?ts={}", js_sys::Date::now());
            let Ok(resp_val) = win.fetch_with_str(&url).await else {
                return;
            };
            let Ok(resp) = resp_val.dyn_into::<web_sys::Response>() else {
                return;
            };
            if !resp.ok() {
                return;
            }
            let Ok(buffer_promise) = resp.array_buffer() else {
                return;
            };
            let Ok(buf_val) = wasm_bindgen_futures::JsFuture::from(buffer_promise).await else {
                return;
            };
            let bytes = js_sys::Uint8Array::new(&buf_val).to_vec();
            let mut demux = FrameDemuxer::new(vec![
                FrameRule::new(TYPE_BENCH_CAPTURE_DATA, 66, MAX_FRAME_PAYLOAD_LEN),
                FrameRule::new(TYPE_LA_CAPTURE_DATA, 8, 32776),
            ]);
            let mut found: Option<CaptureDataFrame> = None;
            demux.feed(&bytes, |raw| {
                if let Some(DecodedPacket::LaCaptureData(frame)) =
                    decode_response_payload(raw.type_id, raw.payload)
                {
                    found = Some(frame);
                }
            });
            if let Some(frame) = found {
                capturing.set(false);
                apply_capture_modes(&frame);
                capture.set(Some(frame));
            }
        });
    });

    view! {
        <HotWireTheme />
        <div class="app-shell hw-app">
            <TopToolbar
                transport=transport
                identity=identity
                capture_config=capture_config
                capturing=capturing
                continuous=continuous
                has_active_outputs=has_active_outputs
                decoder_config=decoder_config
                has_capture=has_capture
                channel_labels=channel_labels
                channel_setup=channel_setup
                drawer_open=drawer_open
                on_toggle_drawer=on_toggle_drawer
                on_connect=on_connect
                on_start_demo=on_start_demo
                on_disconnect=on_disconnect
                on_capture=on_capture
                on_abort=on_abort
                on_toggle_continuous=on_toggle_continuous
                on_release_all=on_release_all
                on_decoder_change=on_decoder_change
                on_export_csv=on_export_csv
                on_export_vcd=on_export_vcd
            />

            <div class="bench-controls" aria-label="Bench channel, self-test and capture controls">
                <button type="button" class:active=move || channel_panel_open.get()
                    on:click=move |_| channel_panel_open.update(|v| *v = !*v)>
                    "CHANNELS"
                </button>
                <span class="bench-channel-count">
                    {move || {
                        let setup = channel_setup.get();
                        let active = setup.iter().filter(|c| c.mode.is_visible()).count();
                        let ad = setup.iter().filter(|c| c.mode == ChannelMode::Analog).count();
                        let do_count = setup.iter().filter(|c| c.mode == ChannelMode::DigitalOut).count();
                        format!("{active}/8 active · {ad} AD · {do_count} DO")
                    }}
                </span>
                <button type="button" class:active=move || self_test.get()
                    on:click=move |_| on_selftest.run(())>"SELF-TEST"</button>
                <button type="button" on:click=move |_| on_load_capture.run(())>"LOAD HW CAPTURE"</button>
                <span class="bench-rate-badge">
                    {move || {
                        let _ = self_test.get();
                        let _ = capture.get();
                        let tb = capture.get().and_then(|c| c.timebase);
                        match tb {
                            Some(tb) => format!(
                                "DIG {} · ADC {} /ch · {}",
                                format_frequency(tb.digital_rate_hz as f64),
                                format_frequency(tb.adc_channel_rate_hz as f64),
                                if self_test.get() { "SELF-TEST" } else { "READY" }
                            ),
                            None => if self_test.get() { "SELF-TEST".into() } else { "READY".into() },
                        }
                    }}
                </span>
            </div>

            <Show when=move || channel_panel_open.get()>
                <ChannelPanel channel_setup=channel_setup on_change=on_channel_change />
            </Show>

            <main class="workspace-split bench-workspace">
                <BenchCanvas
                    capture=capture
                    capturing=capturing
                    decoded_frames=decoded_frames
                    selected_frame_id=selected_frame_id
                    on_select_frame=on_select_frame
                    channel_labels=channel_labels
                    command=waveform_cmd
                    channel_setup=channel_setup
                    channel_views=channel_views
                    effective_vdivs=effective_vdivs
                    selected_channel=selected_channel
                    on_views_changed=persist_views
                />
            </main>

            <ChannelInspector
                selected=selected_channel
                channel_setup=channel_setup
                channel_views=channel_views
                effective_vdivs=effective_vdivs
                on_change=on_channel_change
                on_views_changed=persist_views
            />

            <BottomDrawer
                open=drawer_open
                on_close=on_close_drawer
                identity=identity
                mismatch=flasher_mismatch
                serial_transport=serial_transport
            />

            <FirmwareMismatchModal
                mismatch=mismatch
                on_open_flasher=on_open_flasher_from_mismatch
            />
        </div>
    }
}
