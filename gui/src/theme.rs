//! Design tokens carried over from the OrangeLoaf / Media Forge design system:
//! dark-only, one rationed accent, hairline borders, no drop shadows.

use std::sync::atomic::{AtomicU32, Ordering};

use gpui::{Pixels, Rgba, px, rgb, rgba};

pub const BG: u32 = 0x0809_0a;
pub const RAIL: u32 = 0x0c0d_0f;
pub const SURFACE: u32 = 0x1113_18;
pub const TEXT: u32 = 0xf4f5_f8;
pub const ACCENT: u32 = 0x5e6a_d2;
pub const SUCCESS: u32 = 0x4ade_80;
pub const WARNING: u32 = 0xf2c9_4c;
pub const ERROR: u32 = 0xeb57_57;

/// `rgba(255,255,255,0.07)` — every divider and card border.
#[must_use]
pub fn hairline() -> Rgba {
    rgba(0xffffff12)
}

/// Muted body text (~55% opacity over the dark base).
#[must_use]
pub fn muted() -> Rgba {
    rgba(0xf4f5f88c)
}

/// Faint micro-labels (~40% opacity).
#[must_use]
pub fn faint() -> Rgba {
    rgba(0xf4f5f866)
}

#[must_use]
pub fn warning_soft() -> Rgba {
    rgba(0xf2c94c26)
}

#[must_use]
pub fn accent_soft() -> Rgba {
    rgba(0x5e6ad22e)
}

#[must_use]
pub fn text() -> Rgba {
    rgb(TEXT)
}

/// The UI face. Adwaita Sans ships with GNOME/Arch; GPUI falls back through
/// the system font list when it isn't present.
pub const UI_FONT: &str = "Adwaita Sans";
/// Technical text: paths, commands, logs, timestamps.
pub const MONO_FONT: &str = "JetBrains Mono Nerd Font Mono";

pub const RADIUS: f32 = 8.0;
pub const RADIUS_SM: f32 = 6.0;

/// Default UI scale. The OrangeLoaf web design used 16px root type; the
/// native port originally copied its 8.5–10px micro-labels literally, which
/// reads far too small on a desktop. 1.25 makes body text ~15px, micro-labels
/// ~12px, and page titles ~22px.
pub const DEFAULT_UI_SCALE: f32 = 1.25;

/// Allowed range for the user-facing UI scale setting.
pub const MIN_UI_SCALE: f32 = 0.9;
pub const MAX_UI_SCALE: f32 = 1.75;

static UI_SCALE_BITS: AtomicU32 = AtomicU32::new(DEFAULT_UI_SCALE.to_bits());

/// Sets the active UI scale. Called once per root render from persisted
/// config, before any view metrics are computed.
pub fn set_ui_scale(scale: f32) {
    UI_SCALE_BITS.store(clamp_ui_scale(scale).to_bits(), Ordering::Relaxed);
}

#[must_use]
pub fn ui_scale() -> f32 {
    f32::from_bits(UI_SCALE_BITS.load(Ordering::Relaxed))
}

#[must_use]
pub fn clamp_ui_scale(scale: f32) -> f32 {
    if scale.is_finite() {
        scale.clamp(MIN_UI_SCALE, MAX_UI_SCALE)
    } else {
        DEFAULT_UI_SCALE
    }
}

/// Scales a font size with the active UI scale.
#[must_use]
pub fn font(size: f32) -> Pixels {
    px((size * ui_scale() * 4.0).round() / 4.0)
}

/// Scales a control dimension (height/width) with the active UI scale.
#[must_use]
pub fn dim(size: f32) -> Pixels {
    px((size * ui_scale() * 4.0).round() / 4.0)
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_UI_SCALE, MAX_UI_SCALE, MIN_UI_SCALE, clamp_ui_scale};

    #[test]
    fn ui_scale_is_clamped_and_non_finite_values_fall_back() {
        assert_eq!(clamp_ui_scale(0.1), MIN_UI_SCALE);
        assert_eq!(clamp_ui_scale(9.0), MAX_UI_SCALE);
        assert_eq!(clamp_ui_scale(f32::NAN), DEFAULT_UI_SCALE);
    }
}
