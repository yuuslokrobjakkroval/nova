//! Platform presets and reframing choices.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    /// 1080x1920 vertical, high bitrate, for TikTok / Reels / Shorts.
    TikTok,
    /// Keeps 16:9; lifts sub-1440p sources to 1440p so YouTube serves a better codec.
    YouTube,
    /// Size-targeted so the file fits Discord's upload limit.
    Discord,
}

impl Platform {
    pub const ALL: [Platform; 3] = [Platform::TikTok, Platform::YouTube, Platform::Discord];

    pub fn name(self) -> &'static str {
        match self {
            Platform::TikTok => "tiktok",
            Platform::YouTube => "youtube",
            Platform::Discord => "discord",
        }
    }

    pub fn audio_kbps(self) -> u32 {
        match self {
            Platform::TikTok | Platform::YouTube => 320,
            Platform::Discord => 128,
        }
    }
}

impl fmt::Display for Platform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Platform {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        Platform::ALL
            .into_iter()
            .find(|p| p.name().eq_ignore_ascii_case(s))
            .ok_or_else(|| Error::Invalid(format!("unknown preset '{s}' (use tiktok, youtube or discord)")))
    }
}

/// How a landscape recording becomes a vertical (9:16) video. Only used by TikTok.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub enum Reframe {
    /// Whole frame (or a zoomed region of it) centred over a blurred copy.
    /// `zoom` 1.0 shows everything; 2.0 shows the region half as wide, so text is twice as big.
    /// `focus_x` / `focus_y` (0..1) choose where that region is centred.
    Fit { zoom: f32, focus_x: f32, focus_y: f32 },
    /// Fill the whole 9:16 frame with a full-height slice of the screen, centred at `focus_x`.
    Crop { focus_x: f32 },
    /// Follow the cursor log recorded by `scaler track`, zooming in on clicks and typing.
    Auto,
}

impl Default for Reframe {
    fn default() -> Self {
        Reframe::Fit { zoom: 1.0, focus_x: 0.5, focus_y: 0.5 }
    }
}

impl Reframe {
    pub fn validate(&self) -> Result<()> {
        let unit = |name: &str, v: f32| {
            if (0.0..=1.0).contains(&v) {
                Ok(())
            } else {
                Err(Error::Invalid(format!("{name} must be between 0 and 1, got {v}")))
            }
        };
        match *self {
            Reframe::Fit { zoom, focus_x, focus_y } => {
                if !(1.0..=4.0).contains(&zoom) {
                    return Err(Error::Invalid(format!("zoom must be between 1 and 4, got {zoom}")));
                }
                unit("focus-x", focus_x)?;
                unit("focus-y", focus_y)
            }
            Reframe::Crop { focus_x } => unit("focus-x", focus_x),
            Reframe::Auto => Ok(()),
        }
    }
}

/// Video bitrate (kbps) that makes a `duration_s` video fit in `target_mb` MiB,
/// leaving room for audio and container overhead.
pub fn size_target_kbps(duration_s: f64, target_mb: f64, audio_kbps: u32) -> Result<u32> {
    const SAFETY: f64 = 0.92;
    const MIN_WATCHABLE_KBPS: f64 = 300.0;
    let total_kbits = target_mb * 1024.0 * 1024.0 * 8.0 / 1000.0 * SAFETY;
    let video_kbps = total_kbits / duration_s - audio_kbps as f64;
    if video_kbps < MIN_WATCHABLE_KBPS {
        return Err(Error::Invalid(format!(
            "a {:.1}-minute video cannot fit in {target_mb} MB at watchable quality \
             (it would get {:.0} kbps). Share a YouTube link in Discord instead, \
             or raise --discord-mb (Nitro allows 500).",
            duration_s / 60.0,
            video_kbps.max(0.0)
        )));
    }
    Ok(video_kbps as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_platform() {
        assert_eq!("TikTok".parse::<Platform>().unwrap(), Platform::TikTok);
        assert!("vimeo".parse::<Platform>().is_err());
    }

    #[test]
    fn discord_short_clip_fits() {
        // 60 s into 10 MB: about 1.2 Mbps of video.
        let kbps = size_target_kbps(60.0, 10.0, 128).unwrap();
        assert!((1100..1300).contains(&kbps), "{kbps}");
    }

    #[test]
    fn discord_long_video_rejected() {
        let err = size_target_kbps(20.0 * 60.0, 10.0, 128).unwrap_err();
        assert!(err.to_string().contains("YouTube link"));
    }

    #[test]
    fn reframe_bounds() {
        assert!(Reframe::Fit { zoom: 5.0, focus_x: 0.5, focus_y: 0.5 }.validate().is_err());
        assert!(Reframe::Crop { focus_x: 1.2 }.validate().is_err());
        assert!(Reframe::default().validate().is_ok());
    }
}
