//! Pictures on their way into a file for other programs and out of one. Those programs show the
//! colours that stand there and nothing else, so what our own view does with a picture has to be
//! done before: what is behind it shines through where it lets light through, and a photo that was
//! taken with the camera on its side stands upright.

use std::borrow::Cow;
use std::io::Cursor;

use png::{BitDepth, ColorType, Decoder as PngDecoder, Encoder as PngEncoder, Transformations};
use zune_jpeg::JpegDecoder;

use crate::image::{Image, ImageFormat, MAX_IMAGE_BYTES, camera_notes};

/// Of a picture that has to be taken apart: more would need more memory than a small computer has.
/// A larger one stays as it is.
const MOST_PIXELS: u64 = 1 << 25;

/// How a camera was held. Exif 2.3, 4.6.4: 1 is upright, there are 8 of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Way(u16);

impl Way {
    const UPRIGHT: Self = Self(1);

    /// From a place in the upright picture to the same one among the stored pixels. Both count
    /// from the left and from above, from 0 to 1.
    pub fn stored(self, [x, y]: [f32; 2]) -> [f32; 2] {
        match self.0 {
            2 => [1.0 - x, y],
            3 => [1.0 - x, 1.0 - y],
            4 => [x, 1.0 - y],
            5 => [y, x],
            6 => [y, 1.0 - x],
            7 => [1.0 - y, 1.0 - x],
            8 => [1.0 - y, x],
            _ => [x, y],
        }
    }
}

/// What is behind a picture that lets something through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Ground {
    /// Colours are painted on white.
    White,
    /// Where nothing is painted, nothing shines.
    Black,
    /// Its colours are numbers, which mean the same however much shines through.
    Nothing,
}

/// A picture as it stands in a file for others.
pub(super) struct Outgoing<'a> {
    pub bytes: Cow<'a, [u8]>,
    pub kind: &'static str,
    /// The pixels stay as they are, so the places on the surface have to be turned instead.
    pub way: Way,
}

impl<'a> Outgoing<'a> {
    /// One of the pictures beside the colours, or colours that have some beside them: all of them
    /// have the same places on the surface, so each has to stand upright by itself.
    pub fn upright(image: &'a Image, ground: Ground) -> Self {
        match turned_upright(image) {
            Some(file) => Self::png(file),
            None => Self::of(image, ground),
        }
    }

    pub fn png(file: Vec<u8>) -> Self {
        Self {
            bytes: Cow::Owned(file),
            kind: "image/png",
            way: Way::UPRIGHT,
        }
    }

    pub fn of(image: &'a Image, ground: Ground) -> Self {
        let bytes = image.bytes();
        match image.format() {
            ImageFormat::Png => Self {
                bytes: solid(image, ground).map_or(Cow::Borrowed(bytes), Cow::Owned),
                kind: "image/png",
                way: Way::UPRIGHT,
            },
            ImageFormat::Jpeg => {
                let (bytes, way) = without_notes(bytes);
                Self {
                    bytes,
                    kind: "image/jpeg",
                    way,
                }
            }
        }
    }
}

/// The bytes of a picture from such a file. In it a note about the camera means nothing.
pub(super) fn incoming(bytes: &[u8]) -> Cow<'_, [u8]> {
    match without_notes(bytes) {
        (_, Way::UPRIGHT) => Cow::Borrowed(bytes),
        (bytes, _) => bytes,
    }
}

/// A JPEG without what the camera has written into it, and how it was held. That also takes out
/// where the photo was taken, which nobody expects in a model.
fn without_notes(bytes: &[u8]) -> (Cow<'_, [u8]>, Way) {
    let notes = camera_notes(bytes);
    if notes.is_empty() {
        return (Cow::Borrowed(bytes), Way::UPRIGHT);
    }
    let way = notes.iter().find_map(|(_, way)| *way);
    let mut rest = Vec::with_capacity(bytes.len());
    let mut from = 0;
    for (note, _) in notes {
        rest.extend_from_slice(bytes.get(from..note.start).unwrap_or_default());
        from = note.end;
    }
    rest.extend_from_slice(bytes.get(from..).unwrap_or_default());
    (Cow::Owned(rest), way.map_or(Way::UPRIGHT, Way))
}

/// A picture with 8 bits for each part of a colour, row by row from above.
struct Pixels {
    size: [usize; 2],
    /// 1 or 2 for grey, 3 or 4 for colours; 2 and 4 have an alpha at the end.
    channels: usize,
    parts: Vec<u8>,
}

impl Pixels {
    /// As they are stored. `None` if the picture is too large or cannot be read: only its beginning
    /// is known to be right.
    fn read(image: &Image) -> Option<Self> {
        let [width, height] = image.pixels();
        if u64::from(width) * u64::from(height) > MOST_PIXELS {
            return None;
        }
        let read = match image.format() {
            ImageFormat::Png => Self::of_png(image.bytes())?,
            ImageFormat::Jpeg => Self::of_jpeg(image.bytes())?,
        };
        let [columns, rows] = read.size;
        let is_whole = read.parts.len() == columns * rows * read.channels;
        (is_whole && (1..=4).contains(&read.channels) && !read.parts.is_empty()).then_some(read)
    }

    fn of_png(bytes: &[u8]) -> Option<Self> {
        let mut decoder = PngDecoder::new(Cursor::new(bytes));
        decoder.set_transformations(Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().ok()?;
        let whole = [reader.info().width, reader.info().height];
        let mut parts = vec![0; reader.output_buffer_size()?];
        let frame = reader.next_frame(&mut parts).ok()?;
        parts.truncate(frame.buffer_size());
        // One frame of a moving picture may be smaller than the whole.
        (whole == [frame.width, frame.height]).then_some(Self {
            size: whole.map(|side| side as usize),
            channels: frame.color_type.samples(),
            parts,
        })
    }

    fn of_jpeg(bytes: &[u8]) -> Option<Self> {
        let mut decoder = JpegDecoder::new(Cursor::new(bytes));
        let parts = decoder.decode().ok()?;
        let info = decoder.info()?;
        let size = [info.width, info.height].map(usize::from);
        let channels = parts.len().checked_div(size[0] * size[1])?;
        // Four of them are ink, not light and alpha.
        (channels == 1 || channels == 3).then_some(Self {
            size,
            channels,
            parts,
        })
    }

    fn write(&self) -> Option<Vec<u8>> {
        let mut file = vec![];
        let [width, height] = self.size.map(|side| side as u32);
        let mut encoder = PngEncoder::new(&mut file, width, height);
        encoder.set_color(match self.channels {
            1 => ColorType::Grayscale,
            2 => ColorType::GrayscaleAlpha,
            3 => ColorType::Rgb,
            _ => ColorType::Rgba,
        });
        encoder.set_depth(BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&self.parts).ok()?;
        writer.finish().ok()?;
        Some(file)
    }

    /// A file of at most so many bytes. A photo needs far more of them as a PNG than it did as a
    /// JPEG, and we would not read such a file ourselves: then rather half of the pixels each way.
    fn write_within(mut self, most: usize) -> Option<Vec<u8>> {
        loop {
            let file = self.write()?;
            if file.len() <= most || self.size == [1, 1] {
                return Some(file);
            }
            self = self.halved();
        }
    }

    /// Every pixel is what four of them were together.
    fn halved(&self) -> Self {
        let size = self.size.map(|side| side.div_ceil(2));
        let mut parts = Vec::with_capacity(size[0] * size[1] * self.channels);
        for row in 0..size[1] {
            for column in 0..size[0] {
                let ways = |start: usize, side: usize| 2 * start..side.min(2 * start + 2);
                let start = |row: usize, column: usize| row * self.size[0] + column;
                for channel in 0..self.channels {
                    let (mut sum, mut count) = (0, 0);
                    for y in ways(row, self.size[1]) {
                        for x in ways(column, self.size[0]) {
                            sum += u32::from(self.parts[start(y, x) * self.channels + channel]);
                            count += 1;
                        }
                    }
                    parts.push(((sum + count / 2) / count) as u8);
                }
            }
        }
        let channels = self.channels;
        Self {
            size,
            channels,
            parts,
        }
    }

    /// The parts of the nearest pixel to a place in the picture, from 0 to 1 from the left and
    /// from above.
    fn at(&self, place: [f32; 2]) -> &[u8] {
        let [column, row] = std::array::from_fn(|way| {
            let side = self.size[way];
            ((place[way] * side as f32) as usize).min(side - 1)
        });
        let start = (row * self.size[0] + column) * self.channels;
        &self.parts[start..start + self.channels]
    }

    /// A picture of this size, whose pixels `parts` adds for the place of the middle of each.
    fn drawn(
        size: [usize; 2],
        channels: usize,
        mut parts: impl FnMut([f32; 2], &mut Vec<u8>),
    ) -> Self {
        let [width, height] = size;
        let mut all = Vec::with_capacity(width * height * channels);
        for row in 0..height {
            for column in 0..width {
                let middle = |number: usize, side: usize| (number as f32 + 0.5) / side as f32;
                parts([middle(column, width), middle(row, height)], &mut all);
            }
        }
        Self {
            size,
            channels,
            parts: all,
        }
    }
}

/// Whether its pixels are stored as it is seen.
pub(super) fn is_upright(image: &Image) -> bool {
    without_notes(image.bytes()).1 == Way::UPRIGHT
}

/// Without a note about how the camera was held. `None` if there is none, or nobody can read it.
fn turned_upright(image: &Image) -> Option<Vec<u8>> {
    let (_, way) = without_notes(image.bytes());
    if way == Way::UPRIGHT {
        return None;
    }
    let stored = Pixels::read(image)?;
    let size = image.pixels().map(|side| side as usize);
    let upright = Pixels::drawn(size, stored.channels, |place, parts| {
        parts.extend_from_slice(stored.at(way.stored(place)));
    });
    upright.write_within(MAX_IMAGE_BYTES)
}

/// Both in one picture, as other programs want it: green is how rough it is, blue where it is
/// metal. Where one of them is missing, the other one does not change its number. `None` if nobody
/// can read them.
pub(super) fn rough_and_metallic(
    roughness: Option<&Image>,
    metallic: Option<&Image>,
) -> Option<Vec<u8>> {
    let read = |image: &Image| {
        let (_, way) = without_notes(image.bytes());
        let pixels = Pixels::read(image)?;
        Some((pixels, way, image.pixels().map(|side| side as usize)))
    };
    let roughness = roughness.map(|image| read(image).ok_or(())).transpose();
    let metallic = metallic.map(|image| read(image).ok_or(())).transpose();
    let (roughness, metallic) = (roughness.ok()?, metallic.ok()?);
    let sizes = [&roughness, &metallic].into_iter().flatten();
    let size = sizes.fold([1, 1], |[width, height]: [usize; 2], (_, _, size)| {
        [width.max(size[0]), height.max(size[1])]
    });
    if (size[0] * size[1]) as u64 > MOST_PIXELS {
        return None;
    }
    // Grey says the same with its only part as with all of them.
    let part = |picture: &Option<(Pixels, Way, _)>, place, number: usize| match picture {
        Some((pixels, way, _)) => {
            let parts = pixels.at(way.stored(place));
            parts[if pixels.channels < 3 { 0 } else { number }]
        }
        None => u8::MAX,
    };
    let both = Pixels::drawn(size, 3, |place, parts| {
        let numbers = [part(&roughness, place, 1), part(&metallic, place, 2)];
        parts.extend([u8::MAX, numbers[0], numbers[1]]);
    });
    both.write_within(MAX_IMAGE_BYTES)
}

/// The same picture without holes. `None` if it covers everything anyway, or cannot be read.
fn solid(image: &Image, ground: Ground) -> Option<Vec<u8>> {
    let mut read = Pixels::read(image)?;
    let is_solid = |pixel: &[u8]| pixel.last() == Some(&u8::MAX);
    let has_alpha = read.channels.is_multiple_of(2);
    if !has_alpha || read.parts.chunks_exact(read.channels).all(is_solid) {
        return None;
    }
    let mut solid = Vec::with_capacity(read.parts.len() / read.channels * (read.channels - 1));
    for pixel in read.parts.chunks_exact(read.channels) {
        let Some((&alpha, parts)) = pixel.split_last() else {
            continue;
        };
        let (behind, alpha) = match ground {
            Ground::White => (255, u32::from(alpha)),
            Ground::Black => (0, u32::from(alpha)),
            Ground::Nothing => (0, 255),
        };
        let mixed =
            |&part: &u8| ((u32::from(part) * alpha + behind * (255 - alpha) + 127) / 255) as u8;
        solid.extend(parts.iter().map(mixed));
    }
    read.parts = solid;
    read.channels -= 1;
    read.write_within(MAX_IMAGE_BYTES)
}

/// A PNG of these pixels with red, green, blue and alpha.
#[cfg(test)]
pub(super) fn see_through(width: u32, pixels: &[[u8; 4]]) -> Vec<u8> {
    let mut file = vec![];
    let mut encoder = PngEncoder::new(&mut file, width, pixels.len() as u32 / width);
    encoder.set_color(ColorType::Rgba);
    encoder.set_depth(BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&pixels.concat()).unwrap();
    writer.finish().unwrap();
    file
}

/// What stands in the file of a PNG.
#[cfg(test)]
pub(super) fn pixels(file: &[u8]) -> (ColorType, Vec<u8>) {
    let mut reader = PngDecoder::new(Cursor::new(file)).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut pixels).unwrap();
    (frame.color_type, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(bytes: &[u8]) -> Image {
        Image::new(bytes.into()).unwrap()
    }

    #[test]
    fn what_is_behind_shines_through() {
        let logo = [
            [0, 0, 0, 0],
            [200, 100, 0, 255],
            [0, 0, 0, 128],
            [9, 9, 9, 0],
        ];
        let image = image(&see_through(2, &logo));
        let on = |ground| {
            let out = Outgoing::of(&image, ground);
            assert_eq!((out.kind, out.way), ("image/png", Way::UPRIGHT));
            let (color, pixels) = pixels(&out.bytes);
            assert_eq!(color, ColorType::Rgb);
            pixels
        };
        let expected = [[255; 3], [200, 100, 0], [127; 3], [255; 3]];
        assert_eq!(on(Ground::White), expected.concat());
        let expected = [[0; 3], [200, 100, 0], [0; 3], [0; 3]];
        assert_eq!(on(Ground::Black), expected.concat());
        let expected = [[0; 3], [200, 100, 0], [0; 3], [9; 3]];
        assert_eq!(on(Ground::Nothing), expected.concat());
    }

    #[test]
    fn roughness_and_metal_share_a_picture() {
        let solid = |pixels: &[[u8; 3]]| {
            let pixels: Vec<_> = pixels.iter().map(|&[r, g, b]| [r, g, b, 255]).collect();
            image(&see_through(2, &pixels))
        };
        let rough = solid(&[[0, 10, 0], [0, 20, 0]]);
        let metal = solid(&[[0, 0, 1], [0, 0, 2], [0, 0, 3], [0, 0, 4]]);
        let both = |rough, metal| pixels(&rough_and_metallic(rough, metal).unwrap()).1;
        let together = [[255, 10, 1], [255, 20, 2], [255, 10, 3], [255, 20, 4]];
        assert_eq!(both(Some(&rough), Some(&metal)), together.concat());
        // What is missing leaves the number of the material as it is.
        let alone = [[255, 10, 255], [255, 20, 255]];
        assert_eq!(both(Some(&rough), None), alone.concat());
        let damaged = &see_through(1, &[[1, 2, 3, 255]])[..40];
        assert_eq!(
            rough_and_metallic(Some(&rough), Some(&image(damaged))),
            None
        );
    }

    #[test]
    fn what_would_be_too_large_loses_pixels() {
        let shades = [[0, 10, 20], [100, 110, 120], [200, 210, 220]];
        let picture = Pixels {
            size: [3, 1],
            channels: 3,
            parts: shades.concat(),
        };
        assert_eq!(picture.halved().size, [2, 1]);
        // The last one has nobody beside it.
        assert_eq!(picture.halved().parts, [50, 60, 70, 200, 210, 220]);
        let whole = picture.write().unwrap();
        let read = |file: &[u8]| pixels(file).1.len() / 3;
        let most = whole.len();
        assert_eq!(read(&picture.write_within(most).unwrap()), 3);

        // Noise, which no file makes smaller.
        let mut number = 1_u32;
        let mut noise = || {
            number = number.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (number >> 24) as u8
        };
        let noisy = Pixels {
            size: [64, 64],
            channels: 3,
            parts: std::iter::repeat_with(&mut noise)
                .take(64 * 64 * 3)
                .collect(),
        };
        let file = noisy.write_within(4000).unwrap();
        assert!(file.len() <= 4000);
        assert_eq!(read(&file), 32 * 32);
        let nothing = Pixels {
            size: [1, 1],
            channels: 1,
            parts: vec![7],
        };
        // There is nothing smaller than a pixel.
        assert!(nothing.write_within(0).is_some());
    }

    #[test]
    fn a_picture_that_covers_everything_stays_as_it_is() {
        let solid = see_through(1, &[[1, 2, 3, 255]]);
        // The last one has no pixels at all.
        for bytes in [&solid[..], crate::examples::PIXEL, &solid[..40]] {
            for ground in [Ground::White, Ground::Black, Ground::Nothing] {
                assert_eq!(*Outgoing::of(&image(bytes), ground).bytes, *bytes);
            }
            assert_eq!(*incoming(bytes), *bytes);
        }
    }

    /// Only the segments; 3 wide and 2 high among the stored pixels.
    fn photo(way: Option<u16>) -> Vec<u8> {
        let mut bytes = b"\xff\xd8\xff\xe0\0\x04ab".to_vec();
        if let Some(way) = way {
            let note = b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01";
            bytes.extend(b"\xff\xe1");
            bytes.extend((note.len() as u16 + 6).to_be_bytes());
            bytes.extend(note);
            bytes.extend(way.to_be_bytes());
            bytes.extend([0; 2]);
            // What programs write there says nothing about the way.
            bytes.extend(b"\xff\xed\0\x06IPTC\xff\xe1\0\x05xmp");
        }
        bytes.extend(b"\xff\xc0\0\x07\x08\0\x02\0\x03\xff\xda pixels");
        bytes
    }

    #[test]
    fn a_photo_that_was_taken_on_its_side_stands_upright() {
        let plain = photo(None);
        assert_eq!(*Outgoing::of(&image(&plain), Ground::White).bytes, *plain);
        for way in 1..=8 {
            let photo = photo(Some(way));
            let image = image(&photo);
            let is_on_its_side = way >= 5;
            assert_eq!(image.pixels(), if is_on_its_side { [2, 3] } else { [3, 2] });
            let out = Outgoing::of(&image, Ground::White);
            assert_eq!((&*out.bytes, out.way), (&plain[..], Way(way)));
            let expected = if way == 1 { &photo } else { &plain };
            assert_eq!(&*incoming(&photo), &expected[..]);
        }
        // Where the upper left corner of the upright picture is among the pixels: the standard
        // names the sides on which the first row and the first column are.
        let corner = |way: u16| Way(way).stored([0.0, 0.0]);
        let corners = [1, 2, 3, 4, 5, 6, 7, 8].map(corner);
        let [near, far] = [0.0, 1.0];
        let expected = [
            [[near, near], [far, near], [far, far], [near, far]],
            [[near, near], [near, far], [far, far], [far, near]],
        ];
        assert_eq!(corners, *expected.concat());
        // Going to the right in the upright one: down among the pixels in 5, up in 6.
        assert_eq!(Way(5).stored([1.0, 0.0]), [0.0, 1.0]);
        assert_eq!(Way(6).stored([1.0, 0.0]), [0.0, 0.0]);
    }
}
