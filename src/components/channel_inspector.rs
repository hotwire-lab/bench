use leptos::prelude::*;

use crate::protocol::types::{ChannelMode, ChannelSetup, CHANNELS};

const OUTPUT_OPTIONS: [(u8, &str); 5] = [
    (0, "Low"),
    (1, "High"),
    (2, "1 kHz"),
    (3, "10 kHz"),
    (4, "100 kHz"),
];

#[component]
pub fn ChannelInspector(
    selected: RwSignal<Option<usize>>,
    channel_setup: RwSignal<[ChannelSetup; 8]>,
    on_change: Callback<(usize, ChannelSetup)>,
) -> impl IntoView {
    view! {
        <section class="bench-inspector" aria-label="Selected channel settings">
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
                    <span class="bench-inspector-meta">
                        {move || {
                            let cfg = channel_setup.get()[pin];
                            match cfg.mode {
                                ChannelMode::Analog => {
                                    format!("ADC1_CH{pin} · AUTO V/div · drag tag ↕")
                                }
                                ChannelMode::DigitalIn => "digital input · trigger eligible".to_string(),
                                ChannelMode::DigitalOut => {
                                    format!("output code {} · readback on D{pin}", cfg.out_code)
                                }
                                ChannelMode::Off => "channel off".to_string(),
                            }
                        }}
                    </span>
                })
            }}
        </section>
    }
}
