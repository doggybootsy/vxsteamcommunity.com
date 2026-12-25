const HUE_BUCKETS: usize = 24;
/// How colorful an image has to be (0 - 1) before a hue is picked over the plain average
const MIN_COLORFULNESS: f64 = 0.002;

#[derive(Clone, Copy, Default)]
struct Bucket {
	rgb: [f64; 3],
	weight: f64,
}

impl Bucket {
	fn add(&mut self, rgb: [f64; 3], weight: f64) {
		for (total, channel) in self.rgb.iter_mut().zip(rgb) {
			*total += channel * weight;
		}
		self.weight += weight;
	}
}

/// Picks the most prominent hue from rgba pixels, images without much color use their average instead
pub fn workshop_color(pixels: &[u8]) -> u32 {
	let mut average = Bucket::default();
	let mut hues = [Bucket::default(); HUE_BUCKETS];

	for pixel in pixels.as_chunks::<4>().0 {
		if pixel[3] < 128 {
			continue;
		}

		let rgb = [pixel[0], pixel[1], pixel[2]].map(f64::from);
		let [r, g, b] = rgb;
		average.add(rgb, 1.0);

		let max = r.max(g).max(b);
		let chroma = max - r.min(g).min(b);
		if chroma == 0.0 {
			continue;
		}

		let hue = if max == r {
			((g - b) / chroma + 6.0) % 6.0
		} else if max == g {
			(b - r) / chroma + 2.0
		} else {
			(r - g) / chroma + 4.0
		};

		// Cubed so a small vivid area, like a logo, wins over a large dull background
		let bucket = (hue / 6.0 * HUE_BUCKETS as f64) as usize % HUE_BUCKETS;
		hues[bucket].add(rgb, (chroma / 255.0).powi(3));
	}

	let vivid = hues.into_iter().reduce(|best, hue| if hue.weight > best.weight { hue } else { best }).unwrap_or_default();
	let winner = if vivid.weight > average.weight * MIN_COLORFULNESS { vivid } else { average };
	if winner.weight == 0.0 {
		return 0;
	}

	winner.rgb.iter().fold(0, |color, channel| color << 8 | (channel / winner.weight).round() as u32)
}

/// Stable color for items that don't have a usable thumbnail
pub fn fallback_color(creator_id: &str, item_id: &str) -> u32 {
	let hash = format!("{creator_id}:{item_id}")
		.encode_utf16()
		.fold(0u32, |hash, unit| (hash ^ u32::from(unit)).wrapping_mul(0x45d9f3b));

	hash >> 8 & 0xFFFFFF
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn small_vivid_area_beats_dull_background() {
		let mut pixels = [90, 90, 90, 255].repeat(95);
		pixels.extend([250, 10, 10, 255].repeat(5));
		assert_eq!(workshop_color(&pixels), 0xFA0A0A);
	}

	#[test]
	fn gray_images_use_their_average() {
		assert_eq!(workshop_color(&[[0, 0, 0, 255], [100, 100, 100, 255]].concat()), 0x323232);
	}

	#[test]
	fn transparent_pixels_are_ignored() {
		assert_eq!(workshop_color(&[255, 0, 0, 0]), 0);
	}
}
