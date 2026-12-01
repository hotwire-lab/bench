pub use hotwire_core::protocol::{
    BoardIdentity, CMD_BOOTLOADER, CMD_GET_CAPS, CMD_PING_STATUS, PROTOCOL_SYNC_0, PROTOCOL_SYNC_1,
    TYPE_BOARD_CAPABILITIES,
};
use serde::Deserialize;

pub const MAX_FRAME_PAYLOAD_LEN: usize = 65535; // 66-byte header + 32,768 digital + 2 analog ch

pub const CMD_PIN_FORCE: u8 = 0x10;
pub const CMD_BATCH_FORCE: u8 = 0x11;
pub const CMD_SIG_GEN: u8 = 0x12;
pub const CMD_LA_CAPTURE: u8 = 0x20;
pub const CMD_LA_ABORT: u8 = 0x21;
pub const CMD_BENCH_SELFTEST: u8 = 0x32;
pub const CMD_BENCH_CH_CFG: u8 = 0x33;
pub const CMD_BENCH_APPLY: u8 = 0x34;
pub const CMD_BENCH_TRIG_LVL: u8 = 0x35;
pub const TRIG_FLAG_ANALOG: u8 = 0x04;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelMode {
    Off,
    Analog,
    DigitalIn,
    DigitalOut,
}

impl ChannelMode {
    pub const fn from_u8(value: u8) -> Self {
        match value & 0x03 {
            1 => Self::Analog,
            2 => Self::DigitalIn,
            3 => Self::DigitalOut,
            _ => Self::Off,
        }
    }

    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Analog => 1,
            Self::DigitalIn => 2,
            Self::DigitalOut => 3,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Analog => "AD",
            Self::DigitalIn => "DI",
            Self::DigitalOut => "DO",
        }
    }

    pub const fn is_visible(self) -> bool {
        !matches!(self, Self::Off)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelSetup {
    pub mode: ChannelMode,
    /// 0=Low, 1=High, 2=1 kHz, 3=10 kHz, 4=100 kHz
    pub out_code: u8,
    pub out_duty: u8,
}

impl Default for ChannelSetup {
    fn default() -> Self {
        Self {
            mode: ChannelMode::DigitalIn,
            out_code: 0,
            out_duty: 50,
        }
    }
}

pub fn bench_default_channels() -> [ChannelSetup; 8] {
    let mut channels = [ChannelSetup::default(); 8];
    channels[0].mode = ChannelMode::Analog;
    channels[1].mode = ChannelMode::Analog;
    channels
}

pub const TYPE_STATUS_TELEMETRY: u8 = 0x81;
pub const TYPE_LA_CAPTURE_DATA: u8 = 0x82;
pub const TYPE_BENCH_CAPTURE_DATA: u8 = 0xB2;

pub const BENCH_FLAG_TRIGGERED: u8 = 0x01;
pub const BENCH_FLAG_AUTO: u8 = 0x02;
pub const BENCH_FLAG_ADC_OVERRUN: u8 = 0x04;
pub const BENCH_FLAG_GEN_ON: u8 = 0x08;
pub const BENCH_FLAG_SELFTEST: u8 = 0x10;
pub const BENCH_FLAG_ADC_CLIP: u8 = 0x20;
pub const BENCH_FLAG_DIG_ABORT: u8 = 0x40;

pub const LA_FLAG_TRIGGERED: u16 = 0x0001;
pub const LA_FLAG_AUTO_TIMEOUT: u16 = 0x0002;
pub const LA_FLAG_ABORTED_EARLY: u16 = 0x0004;

/// 0 = Z, 1 = Force 0, 2 = Force 1
pub type PinForceMode = u8;
/// 0 = None, 1 = Pull-Up, 2 = Pull-Down
pub type PinPullMode = u8;
/// 0 = Falling, 1 = Rising, 2 = Any
pub type TriggerEdge = u8;
/// 0 = 0%, 1 = 25%, 2 = 50%, 3 = 75%
pub type PreTriggerRatio = u8;
/// 0 = Off, 1 = Counter/PWM, 2 = UART 115200, 3 = SPI Burst, 4 = I2C 0x3C
pub type SignalGenMode = u8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelDescriptor {
    pub ch: usize,
    pub label: &'static str,
    pub gpio: u8,
    pub color: &'static str,
    /// Future UART terminal role (D6 TX / D7 RX).
    pub uart: Option<&'static str>,
}

pub const CHANNELS: [ChannelDescriptor; 8] = [
    ChannelDescriptor {
        ch: 0,
        label: "D0",
        gpio: 1,
        color: "#58A6FF",
        uart: None,
    },
    ChannelDescriptor {
        ch: 1,
        label: "D1",
        gpio: 2,
        color: "#3FB950",
        uart: None,
    },
    ChannelDescriptor {
        ch: 2,
        label: "D2",
        gpio: 3,
        color: "#D29922",
        uart: None,
    },
    ChannelDescriptor {
        ch: 3,
        label: "D3",
        gpio: 4,
        color: "#F778BA",
        uart: None,
    },
    ChannelDescriptor {
        ch: 4,
        label: "D4",
        gpio: 5,
        color: "#A371F7",
        uart: None,
    },
    ChannelDescriptor {
        ch: 5,
        label: "D5",
        gpio: 6,
        color: "#39C5CF",
        uart: None,
    },
    ChannelDescriptor {
        ch: 6,
        label: "D6",
        gpio: 43,
        color: "#FFA657",
        uart: Some("TX"),
    },
    ChannelDescriptor {
        ch: 7,
        label: "D7",
        gpio: 44,
        color: "#FF7B72",
        uart: Some("RX"),
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RatePreset {
    pub id: u8,
    pub label: &'static str,
    pub hz: u32,
}

pub const RATE_PRESETS: [RatePreset; 11] = [
    RatePreset {
        id: 0,
        label: "1 kHz",
        hz: 1_000,
    },
    RatePreset {
        id: 1,
        label: "10 kHz",
        hz: 10_000,
    },
    RatePreset {
        id: 2,
        label: "50 kHz",
        hz: 50_000,
    },
    RatePreset {
        id: 3,
        label: "100 kHz",
        hz: 100_000,
    },
    RatePreset {
        id: 4,
        label: "250 kHz",
        hz: 250_000,
    },
    RatePreset {
        id: 5,
        label: "500 kHz",
        hz: 500_000,
    },
    RatePreset {
        id: 6,
        label: "1 MHz",
        hz: 1_000_000,
    },
    RatePreset {
        id: 7,
        label: "2 MHz",
        hz: 2_000_000,
    },
    RatePreset {
        id: 8,
        label: "5 MHz",
        hz: 5_000_000,
    },
    RatePreset {
        id: 9,
        label: "10 MHz",
        hz: 10_000_000,
    },
    RatePreset {
        id: 10,
        label: "20 MHz",
        hz: 20_000_000,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DepthPreset {
    pub blocks_kb: u8,
    pub label: &'static str,
}

pub const DEPTH_PRESETS: [DepthPreset; 5] = [
    DepthPreset {
        blocks_kb: 1,
        label: "1k",
    },
    DepthPreset {
        blocks_kb: 4,
        label: "4k",
    },
    DepthPreset {
        blocks_kb: 8,
        label: "8k",
    },
    DepthPreset {
        blocks_kb: 16,
        label: "16k",
    },
    DepthPreset {
        blocks_kb: 32,
        label: "32k",
    },
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StatusTelemetry {
    pub physical_levels: u8,
    pub force_enable_mask: u8,
    pub forced_levels: u8,
    pub contention_mask: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnalogChannel {
    pub pin: u8,
    pub samples_mv: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnalogCapture {
    pub channels: Vec<AnalogChannel>,
    pub sample_rate_hz: u32,
    /// Fractional sample index of the shared trigger inside each analog vector.
    pub trigger_index: f64,
    pub skew_us: Vec<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureTimebase {
    pub digital_rate_hz: u32,
    pub adc_total_rate_hz: u32,
    pub adc_channel_rate_hz: u32,
    pub trigger_us: u64,
    pub digital_t0_us: u64,
    pub adc_t0_us: u64,
    pub adc_trigger_q16: u32,
    pub analog_mask: u8,
    pub mode_mask: u16,
    pub gen_freq_hz: u32,
    pub gen_duty: u16,
    pub gen_start_us: u64,
    pub flags: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CaptureDataFrame {
    pub sample_rate_hz: u32,
    pub trigger_index: usize,
    pub flags: u16,
    pub triggered: bool,
    pub auto_triggered: bool,
    pub aborted_early: bool,
    pub samples: Vec<u8>,
    /// HotWire Bench extension: 2 calibrated analog channels in mV.
    pub analog: Option<AnalogCapture>,
    /// HotWire Bench extension: device-side t0/trigger/rate metadata.
    pub timebase: Option<CaptureTimebase>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct BoardPinMapping {
    pub ch: usize,
    pub label: String,
    pub gpio: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardCapabilities {
    pub board: String,
    pub firmware: Option<String>,
    pub channels: usize,
    pub max_rate_hz: u32,
    pub max_depth: usize,
    pub pins: Vec<BoardPinMapping>,
}

impl BoardCapabilities {
    /// Builds the Logic Analyzer capability view from a shared `0x83` identity.
    pub fn from_identity(id: &BoardIdentity) -> Self {
        let caps = id.capabilities();
        let pins = id
            .raw
            .get("pins")
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default();
        Self {
            board: id.board.clone(),
            firmware: Some(id.firmware.clone()),
            channels: caps.channels.unwrap_or(8) as usize,
            max_rate_hz: caps.max_rate_hz.unwrap_or(20_000_000) as u32,
            max_depth: caps.max_depth.unwrap_or(32_768) as usize,
            pins,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DecodedPacket {
    StatusTelemetry(StatusTelemetry),
    LaCaptureData(CaptureDataFrame),
    BoardCapabilities(BoardIdentity, BoardCapabilities),
}
