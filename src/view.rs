use serde::{Deserialize, Serialize};

/// Per-channel view settings shared by the canvas, bottom bar and app state.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelView {
    /// Vertical ground offset in scope divisions (positive = down).
    pub offset_div: f64,
    /// Manual analog scale in mV/div. `None` keeps auto V/div fitting.
    pub vdiv_mv: Option<f64>,
    /// Digital trace height multiplier (1.0 = default step height).
    pub digital_gain: f64,
}

impl Default for ChannelView {
    fn default() -> Self {
        Self {
            offset_div: 0.0,
            vdiv_mv: None,
            digital_gain: 1.0,
        }
    }
}

pub const VDIV_STEPS_MV: [f64; 6] = [100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0];
pub const DIGITAL_GAIN_STEPS: [f64; 6] = [0.5, 0.75, 1.0, 1.5, 2.0, 3.0];

pub fn format_vdiv(mv: f64) -> String {
    if mv >= 1000.0 {
        format!("{:.1} V/div", mv / 1000.0)
    } else {
        format!("{:.0} mV/div", mv)
    }
}

pub fn sanitize_view(view: &mut ChannelView) {
    if !view.offset_div.is_finite() {
        view.offset_div = 0.0;
    }
    view.offset_div = view.offset_div.clamp(-4.0, 4.0);

    if let Some(vdiv) = view.vdiv_mv {
        if !vdiv.is_finite() || !(100.0..=5000.0).contains(&vdiv) {
            view.vdiv_mv = None;
        }
    }

    if !view.digital_gain.is_finite() {
        view.digital_gain = 1.0;
    }
    view.digital_gain = view.digital_gain.clamp(0.5, 3.0);
}

pub fn format_gain(gain: f64) -> String {
    let mut text = format!("{gain:.2}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    format!("{text}×")
}

pub fn shift_offset(offset_div: f64, delta: f64) -> f64 {
    (offset_div + delta).clamp(-4.0, 4.0)
}

pub fn step_digital_gain(current: f64, direction: i32) -> f64 {
    let idx = DIGITAL_GAIN_STEPS
        .iter()
        .position(|&gain| gain + 0.001 >= current)
        .unwrap_or(DIGITAL_GAIN_STEPS.len() - 1);
    // Wheel down (direction +1) shrinks the step, wheel up enlarges it.
    let next = (idx as i32 - direction).clamp(0, DIGITAL_GAIN_STEPS.len() as i32 - 1) as usize;
    DIGITAL_GAIN_STEPS[next]
}

pub fn step_vdiv(current: Option<f64>, direction: i32) -> Option<f64> {
    let current = current.unwrap_or(1000.0);
    let idx = VDIV_STEPS_MV
        .iter()
        .position(|&step| step + 0.01 >= current)
        .unwrap_or(VDIV_STEPS_MV.len() - 1);
    let next = (idx as i32 + direction).clamp(0, VDIV_STEPS_MV.len() as i32 - 1) as usize;
    Some(VDIV_STEPS_MV[next])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_is_clamped_to_four_divisions() {
        assert_eq!(shift_offset(0.0, 0.2), 0.2);
        assert_eq!(shift_offset(4.0, 1.0), 4.0);
        assert_eq!(shift_offset(-4.0, -1.0), -4.0);
    }

    #[test]
    fn vdiv_wheel_steps_from_auto_and_stops_at_limits() {
        assert_eq!(step_vdiv(None, 1), Some(2000.0));
        assert_eq!(step_vdiv(None, -1), Some(500.0));
        assert_eq!(step_vdiv(Some(5000.0), 1), Some(5000.0));
        assert_eq!(step_vdiv(Some(100.0), -1), Some(100.0));
    }

    #[test]
    fn vdiv_formats_millivolts_and_volts() {
        assert_eq!(format_vdiv(500.0), "500 mV/div");
        assert_eq!(format_vdiv(1000.0), "1.0 V/div");
        assert_eq!(format_vdiv(5000.0), "5.0 V/div");
    }

    #[test]
    fn digital_gain_steps_from_default_and_stops_at_limits() {
        assert_eq!(step_digital_gain(1.0, -1), 1.5);
        assert_eq!(step_digital_gain(1.0, 1), 0.75);
        assert_eq!(step_digital_gain(3.0, -1), 3.0);
        assert_eq!(step_digital_gain(0.5, 1), 0.5);
    }

    #[test]
    fn gain_formats_trimmed_multiplier() {
        assert_eq!(format_gain(0.75), "0.75×");
        assert_eq!(format_gain(1.0), "1×");
        assert_eq!(format_gain(1.5), "1.5×");
        assert_eq!(format_gain(2.0), "2×");
    }

    #[test]
    fn sanitize_clamps_bad_saved_values() {
        let mut view = ChannelView {
            offset_div: 99.0,
            vdiv_mv: Some(50.0),
            digital_gain: 8.0,
        };
        sanitize_view(&mut view);
        assert_eq!(view.offset_div, 4.0);
        assert_eq!(view.vdiv_mv, None);
        assert_eq!(view.digital_gain, 3.0);

        let mut view = ChannelView {
            offset_div: f64::NAN,
            vdiv_mv: Some(f64::INFINITY),
            digital_gain: f64::NAN,
        };
        sanitize_view(&mut view);
        assert_eq!(view.offset_div, 0.0);
        assert_eq!(view.vdiv_mv, None);
        assert_eq!(view.digital_gain, 1.0);
    }

    #[test]
    fn serde_roundtrip_and_legacy_defaults() {
        let views = [ChannelView {
            offset_div: 0.5,
            vdiv_mv: Some(500.0),
            digital_gain: 2.0,
        }; 8];
        let json = serde_json::to_string(&views).unwrap();
        let back: Vec<ChannelView> = serde_json::from_str(&json).unwrap();
        assert_eq!(back.len(), 8);
        assert_eq!(back[0], views[0]);

        let legacy: ChannelView =
            serde_json::from_str(r#"{"offset_div":0.2,"vdiv_mv":null}"#).unwrap();
        assert_eq!(legacy.digital_gain, 1.0);
    }
}
