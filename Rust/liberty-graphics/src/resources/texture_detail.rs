use glam::Vec4;

use crate::PixelFormat;
use crate::resources::{BlockDecoder, PixelConversion};

/** How much of a texture is lost when it is drawn smaller and brought back to its size. */
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextureDetail {
    /** The mean of the squares by which it is off then, where it shows anything, if 1, 2, 4, 8 and 16 of its pixels across
    become one. */
    lost: [f32; Self::STEPS + 1],
}

impl TextureDetail {
    const STEPS: usize = 4;
    /** Of large textures only parts of this size are looked at, as many across and down as this. */
    const SIDE: i32 = 32;
    const MOST_PARTS: i32 = 4;
    /** What is darker or less opaque does not count as showing anything. */
    const LEAST_SHOWN: f32 = 0.04;

    /** The mean of the squares by which it is off if so many of its pixels across become one. Even if it is less than one,
    something is lost: the new pixels do not lie on the old ones, and cut off peaks between them. */
    pub fn lost(&self, pixels: f32) -> f32 {
        if pixels <= 1.0 {
            return self.lost[0] * pixels.powi(3);
        }
        let step = pixels.log2().min(Self::STEPS as f32);
        let before = (step as usize).min(Self::STEPS - 1);
        let (from, to) = (self.lost[before], self.lost[before + 1]);
        from + (to - from) * (step - before as f32)
    }

    pub(crate) fn of(
        format: PixelFormat,
        pixels: &[u8],
        width: i32,
        height: i32,
        pitch: i32,
    ) -> Self {
        let side = Self::SIDE.min(width).min(height) & !3;
        if side < 8 {
            return Self::default();
        }
        // Where the parts begin along an edge, evenly from its start to its end.
        let places = |length: i32| {
            let count = (length / side).min(Self::MOST_PARTS);
            (0..count).map(move |part| ((length - side) * part / (count - 1).max(1)) & !3)
        };
        let mut lost = [0.0f32; Self::STEPS + 1];
        let (mut shown, mut count) = (0, 0);
        for y in places(height) {
            for x in places(width) {
                let Some(part) = Self::part(format, pixels, width, pitch, (x, y), side) else {
                    return Self::default();
                };
                shown += part.iter().filter(|pixel| Self::is_shown(pixel)).count();
                count += part.len();
                Self::add_lost(part, side as usize, &mut lost);
            }
        }
        if shown == 0 {
            return Self::default();
        }
        let parts = count as f32 / (side * side) as f32;
        let scale = count as f32 / shown as f32 / parts;
        let [peaks, steps @ ..] = &mut lost;
        *peaks *= scale;
        let mut sum = 0.0;
        for step in steps {
            sum += *step * scale;
            *step = sum.max(*peaks);
        }
        Self { lost }
    }

    fn is_shown(pixel: &Vec4) -> bool {
        // Textures without alpha are opaque even where they are black, and then only shine.
        let is_seen = pixel.w < 0.99 && pixel.w > Self::LEAST_SHOWN;
        is_seen || pixel.truncate().max_element() > Self::LEAST_SHOWN
    }

    fn square(off: Vec4) -> f32 {
        let square = off * off;
        square.w.max((square.x + square.y + square.z) / 3.0)
    }

    /** The mean square of what is lost of peaks if new pixels as large as the old ones lie anywhere between them. Drawn large,
    a texture has straight slopes between its pixels, and bends at them. Slopes between new pixels miss a bend by a triangle,
    whose square is a 90th of that of the bend on average over all places where they can lie. */
    fn lost_peaks(picture: &[Vec4], side: usize) -> f32 {
        let mut sum = 0.0;
        for y in 1..side - 1 {
            for x in 1..side - 1 {
                let at = y * side + x;
                let bend = |step: usize| {
                    Self::square(picture[at - step] + picture[at + step] - picture[at] * 2.0)
                };
                sum += bend(1) + bend(side);
            }
        }
        sum / (90 * (side - 2) * (side - 2)) as f32
    }

    /** Adds what is lost of peaks, and for every step the mean square of what is lost by it alone. */
    fn add_lost(mut picture: Vec<Vec4>, mut side: usize, lost: &mut [f32; Self::STEPS + 1]) {
        let [peaks, steps @ ..] = lost;
        *peaks += Self::lost_peaks(&picture, side);
        for lost in steps {
            let half = side / 2;
            let small: Vec<Vec4> = (0..half * half)
                .map(|index| {
                    let first = index / half * 2 * side + index % half * 2;
                    let sum = picture[first] + picture[first + 1];
                    (sum + picture[first + side] + picture[first + side + 1]) * 0.25
                })
                .collect();
            let (mut sum, mut count) = (0.0, 0);
            // Every pixel lies between four of the small picture, except at the edges, which are left out.
            for y in 1..side - 1 {
                let (row, near_row) = ((y - 1) / 2 * half, if y % 2 == 1 { 0.75 } else { 0.25 });
                for x in 1..side - 1 {
                    let (left, near) = ((x - 1) / 2, if x % 2 == 1 { 0.75 } else { 0.25 });
                    let across = |row: usize| {
                        small[row + left] * near + small[row + left + 1] * (1.0 - near)
                    };
                    let back = across(row) * near_row + across(row + half) * (1.0 - near_row);
                    sum += Self::square(picture[y * side + x] - back);
                    count += 1;
                }
            }
            *lost += sum / count as f32;
            if half < 4 {
                return;
            }
            (picture, side) = (small, half);
        }
    }

    /** The pixels of a part as they shine, darker where they are less opaque, and how opaque they are. */
    fn part(
        format: PixelFormat,
        pixels: &[u8],
        width: i32,
        pitch: i32,
        (x, y): (i32, i32),
        side: i32,
    ) -> Option<Vec<Vec4>> {
        let mut decoded = vec![0u8; (side * side * 4) as usize];
        if format.is_compressed() {
            let size = format.block_size() as usize;
            let (wide, across) = ((width + 3) / 4, (side / 4) as usize * size);
            let mut blocks = Vec::with_capacity(across * across / size);
            for row in y / 4..(y + side) / 4 {
                let start = (row * wide + x / 4) as usize * size;
                blocks.extend_from_slice(pixels.get(start..start + across)?);
            }
            BlockDecoder::decode(format, &blocks, side, side, &mut decoded);
        } else {
            let layout = format.layout();
            let start = (y * pitch + x * (pitch / width)) as usize;
            PixelConversion::convert(
                &mut decoded,
                side,
                side,
                side * 4,
                PixelFormat::A8R8G8B8.layout(),
                pixels.get(start..)?,
                side,
                side,
                pitch,
                layout,
                &[],
                &[],
            );
        }
        let pixels = decoded.as_chunks::<4>().0.iter();
        Some(
            pixels
                .map(|&[blue, green, red, alpha]| {
                    let pixel = Vec4::new(red as f32, green as f32, blue as f32, 255.0) / 255.0;
                    pixel * (alpha as f32 / 255.0)
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: i32 = 128;

    fn detail(shade: impl Fn(i32, i32) -> f32) -> TextureDetail {
        let pixels: Vec<u8> = (0..SIDE * SIDE)
            .flat_map(|index| {
                let shade = (shade(index % SIDE, index / SIDE) * 255.0) as u8;
                [shade, shade, shade, 255]
            })
            .collect();
        TextureDetail::of(PixelFormat::A8R8G8B8, &pixels, SIDE, SIDE, SIDE * 4)
    }

    #[test]
    fn a_smooth_texture_loses_hardly_anything() {
        let smooth = detail(|x, y| 0.5 + 0.4 * ((x + y) as f32 * 0.05).sin());
        assert!(smooth.lost(2.0).sqrt() < 0.005, "{smooth:?}");
        assert!(smooth.lost(4.0).sqrt() < 0.01, "{smooth:?}");
    }

    #[test]
    fn thin_lines_are_lost() {
        let lines = detail(|x, _| if x % 8 == 0 { 1.0 } else { 0.0 });
        assert!(lines.lost(2.0).sqrt() > 0.3, "{lines:?}");
        assert!(lines.lost(8.0) > lines.lost(2.0));
        assert_eq!(lines.lost(64.0), lines.lost(16.0));
    }

    /** Between two places on a line of values, straight from each to the next. */
    fn between(values: impl Fn(i32) -> f32, place: f32) -> f32 {
        let before = place.floor();
        let (from, to) = (values(before as i32), values(before as i32 + 1));
        from + (to - from) * (place - before)
    }

    #[test]
    fn it_loses_as_much_as_if_it_is_drawn_smaller_and_brought_back() {
        let shade = |x: i32| if x.rem_euclid(8) == 0 { 1.0 } else { 0.0 };
        let lines = detail(|x, _| shade(x));
        for pixels in [1.0f32, 0.5, 0.25] {
            let (mut sum, mut count) = (0.0, 0);
            for start in 0..20 {
                let start = start as f32 / 20.0 * pixels;
                let small = |x: i32| between(shade, start + x as f32 * pixels);
                for place in 0..800 {
                    let place = place as f32 / 100.0;
                    let back = between(small, (place - start) / pixels);
                    sum += (between(shade, place) - back).powi(2);
                    count += 1;
                }
            }
            // One in eight pixels shows something.
            let off = sum / count as f32 * 8.0;
            let ratio = lines.lost(pixels) / off;
            assert!((0.8..1.25).contains(&ratio), "{pixels}: {off} {lines:?}");
        }
    }

    #[test]
    fn what_shows_nothing_does_not_count() {
        let all = detail(|x, y| ((x ^ y) & 1) as f32);
        let part = detail(|x, y| {
            if y < SIDE / 4 {
                ((x ^ y) & 1) as f32
            } else {
                0.0
            }
        });
        assert!(
            (all.lost(2.0) / part.lost(2.0) - 1.0).abs() < 0.2,
            "{all:?} {part:?}"
        );
    }
}
