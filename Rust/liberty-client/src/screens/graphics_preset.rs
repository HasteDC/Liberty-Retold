use crate::PerformanceOptions;
use liberty_graphics::{AntiAliasing, ShadowQuality};
use liberty_rendering::interop::RenderHost;

/** A level of quality, which sets all graphics options that cost time. What is a matter of taste it leaves alone. */
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GraphicsPreset {
    Low,
    Medium,
    High,
}

impl GraphicsPreset {
    pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    /** The one that a player begins with. */
    pub fn recommended() -> Self {
        if RenderHost::started() && RenderHost::pipeline().borrow().is_integrated() {
            Self::Low
        } else {
            Self::High
        }
    }

    pub fn anti_aliasing(self) -> AntiAliasing {
        match self {
            Self::Low => AntiAliasing::Msaa2,
            Self::Medium | Self::High => AntiAliasing::Msaa4,
        }
    }

    /** The names of the options that it sets, and their values. */
    pub fn options(self) -> [(&'static str, f32); 6] {
        let (shadows, asteroid_shadows, ambient_occlusion, nebula_clouds) = match self {
            Self::Low => (ShadowQuality::Low, 0.0, 0.0, 0.5),
            Self::Medium => (ShadowQuality::Medium, 0.0, 1.0, 1.0),
            Self::High => (ShadowQuality::High, 1.0, 1.0, 1.0),
        };
        [
            (PerformanceOptions::SHADOW_QUALITY, shadows as usize as f32),
            (PerformanceOptions::SHADOW_DISTANCE, 4.0),
            (PerformanceOptions::ASTEROID_SHADOWS, asteroid_shadows),
            (PerformanceOptions::AMBIENT_OCCLUSION, ambient_occlusion),
            (PerformanceOptions::VOLUMETRIC_LIGHTING, 1.0),
            (PerformanceOptions::NEBULA_CLOUDS, nebula_clouds),
        ]
    }
}
