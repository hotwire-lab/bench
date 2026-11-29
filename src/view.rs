/// Per-channel view settings shared by the canvas, bottom bar and app state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelView {
    /// Vertical ground offset in scope divisions (positive = down).
    pub offset_div: f64,
    /// Manual analog scale in mV/div. `None` keeps auto V/div fitting.
    pub vdiv_mv: Option<f64>,
}

impl Default for ChannelView {
    fn default() -> Self {
        Self {
            offset_div: 0.0,
            vdiv_mv: None,
        }
    }
}

pub const VDIV_STEPS_MV: [f64; 6] = [100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0];

pub fn format_vdiv(mv: f64) -> String {
    if mv >= 1000.0 {
        format!("{:.1} V/div", mv / 1000.0)
    } else {
        format!("{:.0} mV/div", mv)
    }
}

pub fn shift_offset(offset_div: f64, delta: f64) -> f64 {
    (offset_div + delta).clamp(-4.0, 4.0)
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
}
