use hotwire_core::flasher::{BoardId, FirmwareProfile, FlasherPanel};
use hotwire_core::protocol::{BoardIdentity, FirmwareMismatch, ToolId};
use hotwire_core::ui::BottomSheet;
use leptos::prelude::*;

use crate::transport::serial::SerialTransport;

fn bench_firmware_profiles() -> Vec<FirmwareProfile> {
    vec![FirmwareProfile::for_tool(ToolId::Bench, BoardId::Esp32S3)]
}

#[component]
pub fn BottomDrawer(
    open: RwSignal<bool>,
    on_close: Callback<()>,
    identity: RwSignal<Option<BoardIdentity>>,
    mismatch: RwSignal<Option<FirmwareMismatch>>,
    serial_transport: StoredValue<SerialTransport, LocalStorage>,
) -> impl IntoView {
    view! {
        <BottomSheet
            open=open
            on_close=on_close
            title="⚡ Bench Web Flasher & Pinout"
        >
            <div class="drawer-col">
                <h4>"Web Flasher"</h4>
                <FlasherPanel
                    profiles=bench_firmware_profiles()
                    transport=serial_transport
                    expected_tool=ToolId::Bench
                    identity=identity
                    mismatch=mismatch
                />
            </div>

            <div class="drawer-col">
                <h4>"8-Channel Bench Pinout (3.3 V Logic / ADC)"</h4>
                <p class="hw-flash-hint">
                    "XIAO ESP32-S3: D0–D3 = ADC1 (GPIO1–4), D0–D7 = digital I/O, D6 = UART TX (GPIO43), D7 = UART RX (GPIO44). Internal USB pins are never touched."
                </p>
                <p class="hw-flash-hint">
                    "AD is available on D0–D3. DI/DO covers all D0–D7. DO outputs are 3.3 V square/PWM; the UART terminal is reserved for D6/D7."
                </p>
            </div>
        </BottomSheet>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bench_flasher_profile_uses_bench_s3_prefix() {
        let profiles = bench_firmware_profiles();
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].board_id, "esp32s3");
        assert_eq!(profiles[0].prefix, "HotWire_Bench_XIAO_ESP32S3.ino");
        assert_eq!(profiles[0].base_url, "./firmware");
        assert_eq!(profiles[0].flash_size, "8MB");
    }
}
