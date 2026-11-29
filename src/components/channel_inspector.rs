use leptos::html;
use leptos::prelude::*;

use crate::protocol::types::{ChannelMode, ChannelSetup, CHANNELS};
use crate::view::{
    format_gain, format_vdiv, shift_offset, ChannelView, DIGITAL_GAIN_STEPS, VDIV_STEPS_MV,
};

const OUTPUT_OPTIONS: [(u8, &str); 5] = [
    (0, "Low"),
    (1, "High"),
    (2, "1 kHz"),
    (3, "10 kHz"),
    (4, "100 kHz"),
];

fn output_label(code: u8) -> &'static str {
    OUTPUT_OPTIONS
        .iter()
        .find(|(value, _)| *value == code)
        .map(|(_, label)| *label)
        .unwrap_or("Low")
}

fn chip_meta(cfg: ChannelSetup, view: ChannelView, effective_vdiv: f64) -> String {
    match cfg.mode {
        ChannelMode::Off => "off".to_string(),
        ChannelMode::Analog => format!(
            "{} · {:+.1} div",
            view.vdiv_mv
                .map(format_vdiv)
                .unwrap_or_else(|| format!("~{}", format_vdiv(effective_vdiv))),
            view.offset_div
        ),
        ChannelMode::DigitalIn => {
            format!(
                "{} · {:+.1} div",
                format_gain(view.digital_gain),
                view.offset_div
            )
        }
        ChannelMode::DigitalOut => {
            format!(
                "{} · {} · {:+.1} div",
                output_label(cfg.out_code),
                format_gain(view.digital_gain),
                view.offset_div
            )
        }
    }
}

#[component]
pub fn ChannelInspector(
    selected: RwSignal<Option<usize>>,
    channel_setup: RwSignal<[ChannelSetup; 8]>,
    channel_views: RwSignal<[ChannelView; 8]>,
    effective_vdivs: RwSignal<[f64; 8]>,
    on_change: Callback<(usize, ChannelSetup)>,
    on_views_changed: Callback<()>,
) -> impl IntoView {
    let strip_ref = NodeRef::<html::Div>::new();
    let detail_ref = NodeRef::<html::Div>::new();
    Effect::new(move |_| {
        let Some(pin) = selected.get() else {
            return;
        };
        if let Some(detail) = detail_ref.get() {
            detail.set_scroll_left(0);
        }
        let Some(strip) = strip_ref.get() else {
            return;
        };
        if let Ok(Some(element)) = strip.query_selector(&format!("[data-pin=\"{pin}\"]")) {
            element.scroll_into_view_with_bool(false);
        }
    });

    view! {
        <section class="bench-inspector" aria-label="Channels and selected channel settings">
            <div class="bench-channel-strip" aria-label="All channels" node_ref=strip_ref>
                {CHANNELS
                    .iter()
                    .map(|meta| {
                        let pin = meta.ch;
                        let label = meta.label;
                        let color = meta.color;
                        let uart = meta.uart;
                        view! {
                            <button
                                type="button"
                                class="bench-channel-chip"
                                class:selected=move || selected.get() == Some(pin)
                                class:off=move || channel_setup.get()[pin].mode == ChannelMode::Off
                                aria-pressed=move || (selected.get() == Some(pin)).to_string()
                                aria-label=format!("Select channel {label}")
                                data-pin=pin.to_string()
                                on:click=move |_| selected.set(Some(pin))
                            >
                                <span class="bench-chip-pin" style=format!("color:{color}")>
                                    {label}
                                </span>
                                <span class="bench-chip-mode">
                                    {move || channel_setup.get()[pin].mode.label()}
                                    {uart.map(|u| view! { <em class="bench-uart-badge">{u}</em> })}
                                </span>
                                <span class="bench-chip-meta">
                                    {move || chip_meta(
                                        channel_setup.get()[pin],
                                        channel_views.get()[pin],
                                        effective_vdivs.get()[pin],
                                    )}
                                </span>
                            </button>
                        }
                    })
                    .collect_view()}
            </div>

            <div class="bench-inspector-detail" node_ref=detail_ref>
                {move || {
                    let pin = selected.get()?;
                    let meta = CHANNELS.get(pin)?;
                    let update = move |mode: ChannelMode, out_code: Option<u8>| {
                        let mut next = channel_setup.get_untracked()[pin];
                        next.mode = mode;
                        if let Some(code) = out_code {
                            next.out_code = code;
                        }
                        on_change.run((pin, next));
                    };
                    Some(view! {
                        <span class="bench-inspector-title" style=format!("color:{}", meta.color)>
                            {format!("SEL {}", meta.label)}
                            {meta.uart.map(|u| view! { <em class="bench-uart-badge">{format!("UART {u}")}</em> })}
                        </span>
                        <select
                            aria-label="Selected channel mode"
                            on:change=move |ev| {
                                let mode = ChannelMode::from_u8(
                                    event_target_value(&ev).parse::<u8>().unwrap_or(2),
                                );
                                update(mode, None);
                            }
                        >
                            <option value="0" selected=move || channel_setup.get()[pin].mode == ChannelMode::Off>"Off"</option>
                            <option value="1" disabled={pin > 3} selected=move || channel_setup.get()[pin].mode == ChannelMode::Analog>"AD"</option>
                            <option value="2" selected=move || channel_setup.get()[pin].mode == ChannelMode::DigitalIn>"DI"</option>
                            <option value="3" selected=move || channel_setup.get()[pin].mode == ChannelMode::DigitalOut>"DO"</option>
                        </select>
                        <Show when=move || channel_setup.get()[pin].mode == ChannelMode::DigitalOut>
                            <span class="bench-inspector-label">"OUT"</span>
                            <select
                                aria-label="Selected channel output"
                                on:change=move |ev| {
                                    let code = event_target_value(&ev).parse::<u8>().unwrap_or(0);
                                    update(ChannelMode::DigitalOut, Some(code));
                                }
                            >
                                {OUTPUT_OPTIONS
                                    .iter()
                                    .map(|(code, label)| {
                                        let code = *code;
                                        view! {
                                            <option
                                                value=code.to_string()
                                                selected=move || channel_setup.get()[pin].out_code == code
                                            >
                                                {*label}
                                            </option>
                                        }
                                    })
                                    .collect_view()}
                            </select>
                        </Show>
                        <Show when=move || channel_setup.get()[pin].mode == ChannelMode::Analog>
                            <span class="bench-inspector-label">"SCALE"</span>
                            <select
                                aria-label="Selected channel volts per division"
                                on:change=move |ev| {
                                    let value = event_target_value(&ev);
                                    let next = if value == "auto" {
                                        None
                                    } else {
                                        value.parse::<f64>().ok()
                                    };
                                    channel_views.update(|views| views[pin].vdiv_mv = next);
                                    on_views_changed.run(());
                                }
                            >
                                <option value="auto" selected=move || channel_views.get()[pin].vdiv_mv.is_none()>
                                    "Auto"
                                </option>
                                {VDIV_STEPS_MV
                                    .iter()
                                    .map(|mv| {
                                        let mv = *mv;
                                        view! {
                                            <option
                                                value=mv.to_string()
                                                selected=move || channel_views.get()[pin].vdiv_mv == Some(mv)
                                            >
                                                {format_vdiv(mv)}
                                            </option>
                                        }
                                    })
                                    .collect_view()}
                            </select>
                            <Show when=move || channel_views.get()[pin].vdiv_mv.is_none()>
                                <span class="bench-inspector-auto">
                                    {move || format!("= {}", format_vdiv(effective_vdivs.get()[pin]))}
                                </span>
                            </Show>
                        </Show>
                        <Show when=move || {
                            matches!(
                                channel_setup.get()[pin].mode,
                                ChannelMode::DigitalIn | ChannelMode::DigitalOut
                            )
                        }>
                            <span class="bench-inspector-label">"SCALE"</span>
                            <select
                                aria-label="Selected channel digital height scale"
                                on:change=move |ev| {
                                    let value = event_target_value(&ev).parse::<f64>().unwrap_or(1.0);
                                    channel_views.update(|views| {
                                        views[pin].digital_gain = value.clamp(0.5, 3.0);
                                    });
                                    on_views_changed.run(());
                                }
                            >
                                {DIGITAL_GAIN_STEPS
                                    .iter()
                                    .map(|gain| {
                                        let gain = *gain;
                                        view! {
                                            <option
                                                value=gain.to_string()
                                                selected=move || {
                                                    (channel_views.get()[pin].digital_gain - gain).abs()
                                                        < 0.001
                                                }
                                            >
                                                {format_gain(gain)}
                                            </option>
                                        }
                                    })
                                    .collect_view()}
                            </select>
                        </Show>
                        <span class="bench-inspector-label">"POS"</span>
                        <button
                            type="button"
                            class="bench-step"
                            aria-label="Move selected channel up"
                            title="Move up 0.1 div"
                            on:click=move |_| {
                                channel_views.update(|views| {
                                    views[pin].offset_div =
                                        shift_offset(views[pin].offset_div, -0.1);
                                });
                                on_views_changed.run(());
                            }
                        >
                            "−"
                        </button>
                        <span class="bench-inspector-value">
                            {move || format!("{:+.1} div", channel_views.get()[pin].offset_div)}
                        </span>
                        <button
                            type="button"
                            class="bench-step"
                            aria-label="Move selected channel down"
                            title="Move down 0.1 div"
                            on:click=move |_| {
                                channel_views.update(|views| {
                                    views[pin].offset_div =
                                        shift_offset(views[pin].offset_div, 0.1);
                                });
                                on_views_changed.run(());
                            }
                        >
                            "+"
                        </button>
                        <button
                            type="button"
                            class="bench-reset"
                            aria-label="Reset selected channel position"
                            title="Reset position to 0 div"
                            on:click=move |_| {
                                channel_views.update(|views| views[pin].offset_div = 0.0);
                                on_views_changed.run(());
                            }
                        >
                            "0"
                        </button>
                        <span class="bench-inspector-meta">
                            {move || {
                                let cfg = channel_setup.get()[pin];
                                match cfg.mode {
                                    ChannelMode::Analog => {
                                        format!("ADC1_CH{pin} · drag tag = POS · wheel tag = SCALE")
                                    }
                                    ChannelMode::DigitalIn => {
                                        "digital input · drag tag = POS · wheel tag = SCALE".to_string()
                                    }
                                    ChannelMode::DigitalOut => {
                                        format!(
                                            "output {} · drag tag = POS · wheel tag = SCALE",
                                            output_label(cfg.out_code)
                                        )
                                    }
                                    ChannelMode::Off => "channel off · select mode to enable".to_string(),
                                }
                            }}
                        </span>
                    })
                }}
            </div>
        </section>
    }
}
