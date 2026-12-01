#[cfg(test)]
use hotwire_core::protocol::compute_xor_checksum;
pub use hotwire_core::protocol::{
    build_bootloader_cmd, build_get_caps_cmd, build_ping_status_cmd,
    encode_command_8 as build_command_frame, encode_frame as encode_response_frame,
};
use serde::Deserialize;

use crate::protocol::types::*;

pub fn build_pin_force_cmd(
    channel: u8,
    mode: PinForceMode,
    pull: PinPullMode,
    protect: bool,
) -> [u8; 8] {
    build_command_frame(CMD_PIN_FORCE, channel, mode, pull, u8::from(protect))
}

pub fn build_release_all_cmd() -> [u8; 8] {
    build_pin_force_cmd(0xff, 0, 0, true)
}

#[allow(dead_code)]
pub fn build_batch_force_cmd(
    force_enable_mask: u8,
    forced_level_mask: u8,
    pullup_mask: u8,
) -> [u8; 8] {
    build_command_frame(
        CMD_BATCH_FORCE,
        force_enable_mask,
        forced_level_mask,
        pullup_mask,
        0,
    )
}

#[allow(dead_code)]
pub fn build_sig_gen_cmd(mode: SignalGenMode) -> [u8; 8] {
    build_command_frame(CMD_SIG_GEN, mode, 0, 0, 0)
}

pub fn encode_trigger_config(edge: TriggerEdge, pre_trigger: PreTriggerRatio) -> u8 {
    (edge & 0x03) | ((pre_trigger & 0x03) << 4)
}

pub fn build_la_capture_cmd(
    rate_id: u8,
    trigger_channel: Option<u8>,
    edge: TriggerEdge,
    pre_trigger: PreTriggerRatio,
    blocks_kb: u8,
    analog_trigger: bool,
) -> [u8; 8] {
    let rate = rate_id.min(10);
    let trig_ch = match trigger_channel {
        None => 0xff,
        Some(ch) => ch.min(7),
    };
    let mut trig_cfg = encode_trigger_config(edge, pre_trigger);
    if analog_trigger {
        trig_cfg |= TRIG_FLAG_ANALOG;
    }
    let blocks = blocks_kb.clamp(1, 32);
    build_command_frame(CMD_LA_CAPTURE, rate, trig_ch, trig_cfg, blocks)
}

pub fn build_bench_trig_level_cmd(level_mv: u16) -> [u8; 8] {
    let level = level_mv.min(3300);
    build_command_frame(
        CMD_BENCH_TRIG_LVL,
        (level & 0xFF) as u8,
        (level >> 8) as u8,
        0,
        0,
    )
}

pub fn build_la_abort_cmd() -> [u8; 8] {
    build_command_frame(CMD_LA_ABORT, 0, 0, 0, 0)
}

pub fn build_bench_selftest_cmd(enable: bool) -> [u8; 8] {
    build_command_frame(CMD_BENCH_SELFTEST, u8::from(enable), 0, 0, 0)
}

pub fn build_bench_ch_cfg_cmd(pin: u8, mode: ChannelMode, out_code: u8, out_duty: u8) -> [u8; 8] {
    build_command_frame(
        CMD_BENCH_CH_CFG,
        pin.min(7),
        mode.as_u8(),
        out_code.min(4),
        out_duty.clamp(1, 99),
    )
}

pub fn build_bench_apply_cmd() -> [u8; 8] {
    build_command_frame(CMD_BENCH_APPLY, 0, 0, 0, 0)
}

pub fn decode_status_telemetry(payload: &[u8]) -> Option<StatusTelemetry> {
    if payload.len() != 4 {
        return None;
    }
    Some(StatusTelemetry {
        physical_levels: payload[0],
        force_enable_mask: payload[1],
        forced_levels: payload[2],
        contention_mask: payload[3],
    })
}

pub fn decode_capture_data(payload: &[u8]) -> Option<CaptureDataFrame> {
    if payload.len() < 8 {
        return None;
    }
    let sample_rate_hz = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
    let trigger_index = u16::from_le_bytes([payload[4], payload[5]]) as usize;
    let flags = u16::from_le_bytes([payload[6], payload[7]]);
    let samples = payload[8..].to_vec();
    Some(CaptureDataFrame {
        sample_rate_hz,
        trigger_index,
        flags,
        triggered: (flags & LA_FLAG_TRIGGERED) != 0,
        auto_triggered: (flags & LA_FLAG_AUTO_TIMEOUT) != 0,
        aborted_early: (flags & LA_FLAG_ABORTED_EARLY) != 0,
        samples,
        analog: None,
        timebase: None,
    })
}

fn default_bench_mode_mask() -> u16 {
    // D0/D1 = Analog, D2-D7 = Digital In.
    let mut mask = 0u16;
    for pin in 0..8 {
        let mode = if pin < 2 { 1u16 } else { 2u16 };
        mask |= (mode & 0x03) << (pin * 2);
    }
    mask
}

pub fn decode_bench_capture(payload: &[u8]) -> Option<CaptureDataFrame> {
    if payload.len() < 66 {
        return None;
    }
    let version = payload[0];
    if version != 1 && version != 2 {
        return None;
    }
    let bench_flags = payload[1];
    let digital_rate_hz = u32::from_le_bytes([payload[2], payload[3], payload[4], payload[5]]);
    let adc_total_rate_hz = u32::from_le_bytes([payload[6], payload[7], payload[8], payload[9]]);
    let adc_channel_rate_hz =
        u32::from_le_bytes([payload[10], payload[11], payload[12], payload[13]]);
    let digital_count = u16::from_le_bytes([payload[14], payload[15]]) as usize;
    let adc_count = u16::from_le_bytes([payload[16], payload[17]]) as usize;
    let trigger_index = u16::from_le_bytes([payload[18], payload[19]]) as usize;
    let trigger_us = u64::from_le_bytes(payload[20..28].try_into().ok()?);
    let digital_t0_us = u64::from_le_bytes(payload[28..36].try_into().ok()?);
    let adc_t0_us = u64::from_le_bytes(payload[36..44].try_into().ok()?);
    let adc_trigger_q16 = u32::from_le_bytes([payload[44], payload[45], payload[46], payload[47]]);

    let (analog_mask, mode_mask, gen_freq_hz, gen_duty, gen_start_us) = if version == 2 {
        let analog_mask = payload[48] & 0x0F;
        let mode_mask = u16::from_le_bytes([payload[49], payload[50]]);
        let gen_freq = u32::from_le_bytes([payload[52], payload[53], payload[54], payload[55]]);
        let gen_duty = u16::from_le_bytes([payload[56], payload[57]]);
        let gen_start = u64::from_le_bytes(payload[58..66].try_into().ok()?);
        (analog_mask, mode_mask, gen_freq, gen_duty, gen_start)
    } else {
        let gen_freq = u32::from_le_bytes([payload[48], payload[49], payload[50], payload[51]]);
        let gen_duty = u16::from_le_bytes([payload[52], payload[53]]);
        let gen_start = u64::from_le_bytes(payload[54..62].try_into().ok()?);
        (
            0x03,
            default_bench_mode_mask(),
            gen_freq,
            gen_duty,
            gen_start,
        )
    };

    if digital_count == 0 {
        return None;
    }
    let digital_end = 66 + digital_count;
    let analog_channels = analog_mask.count_ones() as usize;
    let analog_bytes = adc_count.checked_mul(2)?.checked_mul(analog_channels)?;
    if payload.len() < digital_end + analog_bytes {
        return None;
    }
    let samples = payload[66..digital_end].to_vec();

    let analog = if adc_count > 0 && adc_channel_rate_hz > 0 && analog_channels > 0 {
        let mut channels = Vec::with_capacity(analog_channels);
        let mut skew_us = Vec::with_capacity(analog_channels);
        let mut offset = digital_end;
        for pin in 0..4u8 {
            if analog_mask & (1u8 << pin) == 0 {
                continue;
            }
            let mut data = Vec::with_capacity(adc_count);
            for i in 0..adc_count {
                let p = offset + i * 2;
                data.push(u16::from_le_bytes([payload[p], payload[p + 1]]) as f32);
            }
            offset += adc_count * 2;
            let slot = channels.len() as u32;
            let skew = (slot * 1_000_000)
                .checked_div(adc_total_rate_hz)
                .unwrap_or(0) as u16;
            channels.push(AnalogChannel {
                pin,
                samples_mv: data,
            });
            skew_us.push(skew);
        }
        Some(AnalogCapture {
            channels,
            sample_rate_hz: adc_channel_rate_hz,
            trigger_index: adc_trigger_q16 as f64 / 65536.0,
            skew_us,
        })
    } else {
        None
    };

    let triggered = (bench_flags & BENCH_FLAG_TRIGGERED) != 0;
    let auto_triggered = (bench_flags & BENCH_FLAG_AUTO) != 0;
    let aborted_early = (bench_flags & BENCH_FLAG_DIG_ABORT) != 0;
    Some(CaptureDataFrame {
        sample_rate_hz: digital_rate_hz,
        trigger_index,
        flags: 0,
        triggered,
        auto_triggered,
        aborted_early,
        samples,
        analog,
        timebase: Some(CaptureTimebase {
            digital_rate_hz,
            adc_total_rate_hz,
            adc_channel_rate_hz,
            trigger_us,
            digital_t0_us,
            adc_t0_us,
            adc_trigger_q16,
            analog_mask,
            mode_mask,
            gen_freq_hz,
            gen_duty,
            gen_start_us,
            flags: bench_flags,
        }),
    })
}

#[derive(Deserialize)]
struct RawBoardCaps {
    board: String,
    firmware: Option<String>,
    channels: usize,
    #[serde(rename = "maxRateHz")]
    max_rate_hz: Option<u32>,
    #[serde(rename = "maxDepth")]
    max_depth: Option<usize>,
    pins: Option<Vec<BoardPinMapping>>,
}

pub fn decode_board_capabilities(payload: &[u8]) -> Option<(BoardIdentity, BoardCapabilities)> {
    let identity = BoardIdentity::decode_capabilities(payload)?;
    let parsed: RawBoardCaps = serde_json::from_value(identity.raw.clone()).ok()?;
    let caps = BoardCapabilities {
        board: parsed.board,
        firmware: parsed.firmware,
        channels: parsed.channels,
        max_rate_hz: parsed.max_rate_hz.unwrap_or(20_000_000),
        max_depth: parsed.max_depth.unwrap_or(32768),
        pins: parsed.pins.unwrap_or_default(),
    };
    Some((identity, caps))
}

pub fn decode_response_payload(type_id: u8, payload: &[u8]) -> Option<DecodedPacket> {
    match type_id {
        TYPE_STATUS_TELEMETRY => {
            decode_status_telemetry(payload).map(DecodedPacket::StatusTelemetry)
        }
        TYPE_LA_CAPTURE_DATA => decode_capture_data(payload).map(DecodedPacket::LaCaptureData),
        TYPE_BENCH_CAPTURE_DATA => decode_bench_capture(payload).map(DecodedPacket::LaCaptureData),
        TYPE_BOARD_CAPABILITIES => decode_board_capabilities(payload)
            .map(|(id, caps)| DecodedPacket::BoardCapabilities(id, caps)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_valid_cmd(frame: &[u8; 8]) {
        assert_eq!(frame[0], PROTOCOL_SYNC_0);
        assert_eq!(frame[1], PROTOCOL_SYNC_1);
        assert_eq!(frame[7], compute_xor_checksum(&frame[..7]));
    }

    #[test]
    fn builds_valid_8_byte_commands() {
        let ping = build_ping_status_cmd();
        assert_valid_cmd(&ping);
        assert_eq!(ping[2], CMD_PING_STATUS);

        let caps = build_get_caps_cmd();
        assert_valid_cmd(&caps);
        assert_eq!(caps[2], CMD_GET_CAPS);

        let force = build_pin_force_cmd(6, 2, 1, true);
        assert_valid_cmd(&force);
        assert_eq!(&force[2..7], &[CMD_PIN_FORCE, 6, 2, 1, 1]);

        let release = build_release_all_cmd();
        assert_valid_cmd(&release);
        assert_eq!(&release[2..7], &[CMD_PIN_FORCE, 0xff, 0, 0, 1]);

        let batch = build_batch_force_cmd(0x0f, 0x05, 0xf0);
        assert_valid_cmd(&batch);
        assert_eq!(&batch[2..7], &[CMD_BATCH_FORCE, 0x0f, 0x05, 0xf0, 0x00]);

        let ch = build_bench_ch_cfg_cmd(3, ChannelMode::Analog, 0, 50);
        assert_valid_cmd(&ch);
        assert_eq!(&ch[2..7], &[CMD_BENCH_CH_CFG, 3, 1, 0, 50]);
        let apply = build_bench_apply_cmd();
        assert_valid_cmd(&apply);
        assert_eq!(apply[2], CMD_BENCH_APPLY);

        let la_cap = build_la_capture_cmd(10, Some(3), 1, 2, 32, false);
        assert_valid_cmd(&la_cap);
        assert_eq!(&la_cap[2..7], &[CMD_LA_CAPTURE, 10, 3, 0x21, 32]);

        let la_free = build_la_capture_cmd(0, None, 0, 0, 16, false);
        assert_valid_cmd(&la_free);
        assert_eq!(&la_free[2..7], &[CMD_LA_CAPTURE, 0, 0xff, 0x00, 16]);

        let la_75 = build_la_capture_cmd(8, Some(6), 0, 3, 8, false);
        assert_valid_cmd(&la_75);
        assert_eq!(&la_75[2..7], &[CMD_LA_CAPTURE, 8, 6, 0x30, 8]);

        let analog = build_la_capture_cmd(6, Some(0), 1, 2, 32, true);
        assert_valid_cmd(&analog);
        assert_eq!(&analog[2..7], &[CMD_LA_CAPTURE, 6, 0, 0x25, 32]);

        let level = build_bench_trig_level_cmd(1650);
        assert_valid_cmd(&level);
        assert_eq!(&level[2..7], &[CMD_BENCH_TRIG_LVL, 0x72, 0x06, 0, 0]);

        let sig = build_sig_gen_cmd(2);
        assert_valid_cmd(&sig);
        assert_eq!(&sig[2..7], &[CMD_SIG_GEN, 2, 0, 0, 0]);

        let abort = build_la_abort_cmd();
        assert_valid_cmd(&abort);
        assert_eq!(abort[2], CMD_LA_ABORT);

        let boot = build_bootloader_cmd();
        assert_valid_cmd(&boot);
        assert_eq!(boot[2], CMD_BOOTLOADER);
    }

    #[test]
    fn encodes_and_decodes_telemetry_capture_and_caps() {
        let tel_payload = [0b1010_0101u8, 0b0000_1111, 0b0000_0101, 0b1000_0000];
        let tel_frame = encode_response_frame(TYPE_STATUS_TELEMETRY, &tel_payload);
        assert_eq!(tel_frame.len(), 10);
        assert_eq!(tel_frame[9], compute_xor_checksum(&tel_frame[..9]));
        assert_eq!(
            decode_status_telemetry(&tel_payload),
            Some(StatusTelemetry {
                physical_levels: 0xa5,
                force_enable_mask: 0x0f,
                forced_levels: 0x05,
                contention_mask: 0x80,
            })
        );

        let mut cap_payload = vec![0u8; 8 + 4];
        cap_payload[0..4].copy_from_slice(&20_000_000u32.to_le_bytes());
        cap_payload[4..6].copy_from_slice(&2u16.to_le_bytes());
        cap_payload[6..8]
            .copy_from_slice(&(LA_FLAG_TRIGGERED | LA_FLAG_ABORTED_EARLY).to_le_bytes());
        cap_payload[8..12].copy_from_slice(&[1, 2, 3, 4]);
        let decoded = decode_capture_data(&cap_payload).expect("valid capture");
        assert_eq!(decoded.sample_rate_hz, 20_000_000);
        assert_eq!(decoded.trigger_index, 2);
        assert!(decoded.triggered);
        assert!(!decoded.auto_triggered);
        assert!(decoded.aborted_early);
        assert_eq!(decoded.samples, vec![1, 2, 3, 4]);

        let mut timeout_payload = vec![0u8; 8];
        timeout_payload[6..8].copy_from_slice(&LA_FLAG_AUTO_TIMEOUT.to_le_bytes());
        assert!(
            decode_capture_data(&timeout_payload)
                .unwrap()
                .auto_triggered
        );

        let json = br#"{"board":"XIAO-ESP32-S3","channels":8,"maxRateHz":20000000,"maxDepth":32768,"pins":[{"ch":0,"label":"D0","gpio":1}]}"#;
        let (_, caps) = decode_board_capabilities(json).expect("valid caps");
        assert_eq!(caps.board, "XIAO-ESP32-S3");
        assert_eq!(caps.max_depth, 32768);
    }

    #[test]
    fn decodes_bench_analog_timebase_payload() {
        let digital = [0b0000_0001u8, 0b0000_0010, 0b0000_0100, 0b0000_1000];
        let mut payload = vec![0u8; 66];
        payload[0] = 1;
        payload[1] = BENCH_FLAG_TRIGGERED | BENCH_FLAG_SELFTEST;
        payload[2..6].copy_from_slice(&1_000_000u32.to_le_bytes());
        payload[6..10].copy_from_slice(&83_333u32.to_le_bytes());
        payload[10..14].copy_from_slice(&41_666u32.to_le_bytes());
        payload[14..16].copy_from_slice(&(digital.len() as u16).to_le_bytes());
        payload[16..18].copy_from_slice(&2u16.to_le_bytes());
        payload[18..20].copy_from_slice(&2u16.to_le_bytes());
        payload[20..28].copy_from_slice(&1_000u64.to_le_bytes());
        payload[28..36].copy_from_slice(&900u64.to_le_bytes());
        payload[36..44].copy_from_slice(&950u64.to_le_bytes());
        payload[44..48].copy_from_slice(&(1u32 << 16).to_le_bytes());
        payload[48..52].copy_from_slice(&10_000u32.to_le_bytes());
        payload[52..54].copy_from_slice(&50u16.to_le_bytes());
        payload[54..62].copy_from_slice(&800u64.to_le_bytes());
        payload[62..64].copy_from_slice(&0u16.to_le_bytes());
        payload[64..66].copy_from_slice(&12u16.to_le_bytes());
        payload.extend_from_slice(&digital);
        for value in [100u16, 2000] {
            payload.extend_from_slice(&value.to_le_bytes());
        }
        for value in [300u16, 3100] {
            payload.extend_from_slice(&value.to_le_bytes());
        }

        let decoded = decode_bench_capture(&payload).expect("valid Bench frame");
        assert_eq!(decoded.sample_rate_hz, 1_000_000);
        assert_eq!(decoded.trigger_index, 2);
        assert!(decoded.triggered);
        assert!(!decoded.auto_triggered);
        assert_eq!(decoded.samples, digital);
        let analog = decoded.analog.expect("analog channels");
        assert_eq!(analog.channels[0].samples_mv, vec![100.0, 2000.0]);
        assert_eq!(analog.channels[1].samples_mv, vec![300.0, 3100.0]);
        assert_eq!(analog.trigger_index, 1.0);
        let tb = decoded.timebase.expect("timebase");
        assert_eq!(tb.trigger_us, 1_000);
        assert_eq!(tb.adc_trigger_q16, 1 << 16);
        assert_eq!(tb.gen_freq_hz, 10_000);
    }
}
