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
pub fn ChannelPanel(
    channel_setup: RwSignal<[ChannelSetup; 8]>,
    on_change: Callback<(usize, ChannelSetup)>,
) -> impl IntoView {
    view! {
        <section class="bench-channel-panel" aria-label="Channel configuration">
            <div class="bench-channel-panel-head">
                <strong>"CHANNELS · max 8"</strong>
                <span>"AD: D0–D3 · DI/DO: D0–D7 · D6/D7 reserved for future UART terminal"</span>
            </div>
            <div class="bench-channel-grid">
                {CHANNELS
                    .iter()
                    .map(|meta| {
                        let pin = meta.ch;
                        let label = meta.label;
                        let uart = meta.uart;
                        let color = meta.color;
                        let update = move |mode: ChannelMode, out_code: Option<u8>| {
                            let mut cfg = channel_setup.get_untracked()[pin];
                            cfg.mode = mode;
                            if let Some(code) = out_code {
                                cfg.out_code = code;
                            }
                            on_change.run((pin, cfg));
                        };
                        view! {
                            <div class="bench-channel-row">
                                <span class="bench-channel-pin" style=format!("color:{color}")>
                                    {label}
                                    {uart.map(|u| view! { <em class="bench-uart-badge">{format!("UART {u}")}</em> })}
                                </span>
                                <select
                                    aria-label=format!("{} mode", label)
                                    on:change=move |ev| {
                                        let mode = ChannelMode::from_u8(
                                            event_target_value(&ev).parse::<u8>().unwrap_or(2),
                                        );
                                        update(mode, None);
                                    }
                                >
                                    <option value="0" selected=move || channel_setup.get()[pin].mode == ChannelMode::Off>"Off"</option>
                                    <option
                                        value="1"
                                        disabled={pin > 3}
                                        selected=move || channel_setup.get()[pin].mode == ChannelMode::Analog
                                    >
                                        "AD"
                                    </option>
                                    <option value="2" selected=move || channel_setup.get()[pin].mode == ChannelMode::DigitalIn>"DI"</option>
                                    <option value="3" selected=move || channel_setup.get()[pin].mode == ChannelMode::DigitalOut>"DO"</option>
                                </select>
                                <Show when=move || channel_setup.get()[pin].mode == ChannelMode::DigitalOut>
                                    <select
                                        aria-label=format!("{} output", label)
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
                            </div>
                        }
                    })
                    .collect_view()}
            </div>
        </section>
    }
}
