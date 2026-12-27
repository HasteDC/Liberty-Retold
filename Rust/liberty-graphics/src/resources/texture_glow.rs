use glam::Vec3;

use crate::PixelFormat;
use crate::resources::{BlockDecoder, PixelConversion};

/** How a texture glows, if it is drawn as light. */
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextureGlow {
    /** Its colour on average, darker where it is less opaque. */
    pub color: Vec3,
    /** How much more energy it gives off than if it had this colour everywhere. */
    pub peak: f32,
}

impl TextureGlow {
    /** Of large textures, only every so many pixels are looked at. */
    const MOST_ACROSS: i32 = 32;

    pub(crate) fn of(
        format: PixelFormat,
        pixels: &[u8],
        width: i32,
        height: i32,
        pitch: i32,
    ) -> Self {
        let step = (width.max(height) / Self::MOST_ACROSS).max(1);
        let (across, down) = ((width / step).max(1), (height / step).max(1));
        let mut picked = vec![0u8; (across * down * 4) as usize];
        if format.is_compressed() {
            let size = format.block_size() as usize;
            let (blocks_across, blocks_down) = ((across + 3) / 4, (down + 3) / 4);
            let mut blocks = Vec::with_capacity((blocks_across * blocks_down) as usize * size);
            let wide = ((width + 3) / 4).max(1);
            for y in 0..blocks_down {
                for x in 0..blocks_across {
                    let start = ((y * step * wide + x * step) as usize) * size;
                    match pixels.get(start..start + size) {
                        Some(block) => blocks.extend_from_slice(block),
                        None => return Self::default(),
                    }
                }
            }
            BlockDecoder::decode(format, &blocks, across, down, &mut picked);
        } else {
            let layout = format.layout();
            let mut row = vec![0u8; (width * 4) as usize];
            for y in 0..down {
                let start = (y * step * pitch) as usize;
                let Some(source) = pixels.get(start..start + pitch as usize) else {
                    return Self::default();
                };
                PixelConversion::convert(
                    &mut row,
                    width,
                    1,
                    width * 4,
                    PixelFormat::A8R8G8B8.layout(),
                    source,
                    width,
                    1,
                    pitch,
                    layout,
                    &[],
                    &[],
                );
                for x in 0..across {
                    let to = ((y * across + x) * 4) as usize;
                    let from = (x * step * 4) as usize;
                    picked[to..to + 4].copy_from_slice(&row[from..from + 4]);
                }
            }
        }
        let pixels = picked.as_chunks::<4>().0;
        let (mut color, mut energy) = (Vec3::ZERO, Vec3::ZERO);
        for &[blue, green, red, alpha] in pixels {
            let shown = Vec3::new(red as f32, green as f32, blue as f32) / 255.0;
            let shown = shown * (alpha as f32 / 255.0);
            color += shown;
            energy += shown.powf(2.2);
        }
        color /= pixels.len() as f32;
        energy /= pixels.len() as f32;
        let even = color.powf(2.2).max_element();
        Self {
            color,
            peak: if even > 0.0 {
                energy.max_element() / even
            } else {
                0.0
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_texture_that_is_half_dark_has_a_peak() {
        let (width, height) = (64, 64);
        let mut pixels = Vec::new();
        for _ in 0..height {
            for x in 0..width {
                pixels.extend_from_slice(if x < width / 2 {
                    &[0, 0, 255, 255]
                } else {
                    &[255, 255, 255, 0]
                });
            }
        }
        let glow = TextureGlow::of(PixelFormat::A8R8G8B8, &pixels, width, height, width * 4);
        assert!(glow.color.abs_diff_eq(Vec3::new(0.5, 0.0, 0.0), 0.001));
        assert!((glow.peak - 0.5 / 0.5f32.powf(2.2)).abs() < 0.001);
    }
}
