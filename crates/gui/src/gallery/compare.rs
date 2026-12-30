//! Two pictures of a screen: whether they show the same, and where they do not.
use std::{
    collections::BTreeSet,
    fmt::{self, Display},
    fs::File,
    io::{BufReader, BufWriter},
    path::Path,
};

/// Pixels to the side of a block.
const BLOCK: usize = 16;
/// A pixel is another one if a colour of it is farther off than this, of 255. A picture that hangs is up to 4 off, see
/// [`Picture::write`], and the rest is for a computer that rounds in another way.
const OFF: u8 = 8;
/// So many of them make another block, of its 256.
const MANY: usize = 4;
/// What has changed, in the picture that shows where.
const SHOWN: [u8; 3] = [255, 0, 255];

pub struct Picture {
    width: usize,
    pixels: Vec<[u8; 3]>,
}

/// How a picture is not the one that hangs.
pub struct Change {
    /// How many blocks are others, and the box around them: left, top, right and bottom.
    pub blocks: usize,
    pub around: [usize; 4],
    /// The farthest that a colour is off.
    pub most: u8,
}

impl Display for Change {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [left, top, right, bottom] = self.around;
        write!(
            to,
            "{} blocks between {left},{top} and {right},{bottom}, by up to {} of 255",
            self.blocks, self.most
        )
    }
}

/// How far apart two pixels are in the colour in which they are farthest apart.
fn apart(one: [u8; 3], other: [u8; 3]) -> u8 {
    let [r, g, b] = [0, 1, 2].map(|i| one[i].abs_diff(other[i]));
    r.max(g).max(b)
}

impl Picture {
    pub fn read(file: &Path) -> Self {
        let own = File::open(file).unwrap_or_else(|why| panic!("{}: {why}", file.display()));
        let mut decoder = png::Decoder::new(BufReader::new(own));
        decoder.set_transformations(png::Transformations::EXPAND);
        let mut reader = decoder.read_info().unwrap();
        let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut bytes).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgb);
        Self {
            width: info.width as usize,
            pixels: bytes.as_chunks().0.to_vec(),
        }
    }

    /// Writes it with 256 colours at most, which makes it a third as large: the levels of a colour are 8 apart.
    pub fn write(&self, file: &Path) {
        let coarse = |step: u8| {
            let level = move |own: u8| own - own % step + step / 2;
            self.pixels.iter().map(move |own| own.map(level))
        };
        let (step, palette) = [8, 16, 32]
            .into_iter()
            .map(|step| (step, coarse(step).collect::<BTreeSet<_>>()))
            .find(|(_, own)| own.len() <= 256)
            .expect("a screen of few colours");
        let palette: Vec<[u8; 3]> = palette.into_iter().collect();
        let number = |own: [u8; 3]| palette.binary_search(&own).unwrap() as u8;
        let bytes: Vec<u8> = coarse(step).map(number).collect();
        let out = BufWriter::new(File::create(file).unwrap());
        let height = self.pixels.len() / self.width;
        let mut encoder = png::Encoder::new(out, self.width as u32, height as u32);
        encoder.set_color(png::ColorType::Indexed);
        encoder.set_palette(palette.concat());
        encoder.set_compression(png::Compression::High);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&bytes).unwrap();
    }

    /// What is not as in the picture that hangs. None if both show the same.
    pub fn change(&self, hangs: &Self) -> Option<Change> {
        let height = self.pixels.len() / self.width;
        if (self.width, self.pixels.len()) != (hangs.width, hangs.pixels.len()) {
            return Some(Change {
                blocks: self.pixels.len().div_ceil(BLOCK * BLOCK),
                around: [0, 0, self.width, height],
                most: 255,
            });
        }
        let row = self.width.div_ceil(BLOCK);
        let mut others = vec![0; row * height.div_ceil(BLOCK)];
        let mut most = 0;
        for (i, (own, hung)) in self.pixels.iter().zip(&hangs.pixels).enumerate() {
            let off = apart(*own, *hung);
            most = most.max(off);
            if off > OFF {
                others[i / self.width / BLOCK * row + i % self.width / BLOCK] += 1;
            }
        }
        let others = others.iter().enumerate();
        let blocks: Vec<[usize; 2]> = others
            .filter(|(_, many)| **many >= MANY)
            .map(|(i, _)| [i % row * BLOCK, i / row * BLOCK])
            .collect();
        let first = |side: usize| blocks.iter().map(|own| own[side]).min();
        let last = |side: usize| blocks.iter().map(|own| own[side] + BLOCK).max();
        Some(Change {
            blocks: blocks.len(),
            around: [
                first(0)?,
                first(1)?,
                last(0)?.min(self.width),
                last(1)?.min(height),
            ],
            most,
        })
    }

    /// This one in the dark, and in a glaring colour what is not as in the one that hangs.
    pub fn differs(&self, hangs: &Self) -> Self {
        let is_as_large = self.width == hangs.width;
        let pixels = self.pixels.iter().enumerate().map(|(i, own)| {
            let hung = hangs.pixels.get(i).filter(|_| is_as_large);
            match hung.is_some_and(|hung| apart(*own, *hung) <= OFF) {
                true => own.map(|level| level / 3),
                false => SHOWN,
            }
        });
        Self {
            width: self.width,
            pixels: pixels.collect(),
        }
    }
}

/// The picture of the ride that hangs, with something done to it.
#[cfg(test)]
mod tests {
    use super::*;
    use std::array;

    fn ride() -> Picture {
        Picture::read(&super::super::hangs("ride"))
    }

    /// The same with other pixels, each by its place and the whole picture.
    fn with(
        own: &Picture,
        pixel: impl Fn([usize; 2], &dyn Fn([usize; 2]) -> [u8; 3]) -> [u8; 3],
    ) -> Picture {
        let at = |[x, y]: [usize; 2]| own.pixels[y * own.width + x];
        let places = (0..own.pixels.len()).map(|i| [i % own.width, i / own.width]);
        Picture {
            width: own.width,
            pixels: places.map(|place| pixel(place, &at)).collect(),
        }
    }

    /// Where the target and its name are.
    fn is_target([x, y]: [usize; 2]) -> bool {
        (30..260).contains(&x) && (228..330).contains(&y)
    }

    #[test]
    fn what_breaks_a_screen_is_seen() {
        let ride = ride();
        let moved = with(&ride, |[x, y], at| match is_target([x, y]) {
            true => at([x, y - 4]),
            false => at([x, y]),
        });
        let cut = with(&ride, |place, at| match is_target(place) && place[0] > 80 {
            true => at([0, 0]),
            false => at(place),
        });
        let another_colour = with(&ride, |place, at| match is_target(place) {
            true => at(place).map(|level| (f32::from(level) * 0.92) as u8),
            false => at(place),
        });
        for broken in [moved, cut, another_colour] {
            let change = broken.change(&ride).unwrap();
            let [left, top, right, bottom] = change.around;
            // there and nowhere else
            assert!(
                left >= 16 && top >= 224 && right <= 272 && bottom <= 336,
                "{change}"
            );
        }
    }

    #[test]
    fn what_a_computer_rounds_in_another_way_is_not() {
        let ride = ride();
        let rounded = with(&ride, |[x, y], at| {
            let own = at([x, y]);
            array::from_fn(|i| own[i].saturating_add_signed([-4, 0, 4][(x + y + i) % 3]))
        });
        assert!(rounded.change(&ride).is_none());
        assert!(ride.change(&ride).is_none());
    }
}
