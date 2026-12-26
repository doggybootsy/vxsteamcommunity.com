/// A single tint drives the sidebar, theme-color metadata and custom emojis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tint {
	pub name: &'static str,
	pub rgb: u32,
}

const fn tint(name: &'static str, rgb: u32) -> Tint {
	Tint { name, rgb }
}

const STEAM: Tint = tint("sky", 0x66c0f4);
const SILVER: Tint = tint("silver", 0xaeb9c8);
const PALETTE: [Tint; 48] = [
	tint("red", 0xff7075),
	tint("orange", 0xff9a54),
	tint("gold", 0xf7cd55),
	tint("lime", 0xadd961),
	tint("green", 0x57d88b),
	tint("teal", 0x38d3bf),
	STEAM,
	tint("blue", 0x7895ff),
	tint("violet", 0xab8bff),
	tint("magenta", 0xe480f5),
	tint("pink", 0xff78b2),
	SILVER,
	tint("coral", 0xff8266),
	tint("amber", 0xffad42),
	tint("lemon", 0xecec69),
	tint("leaf", 0x82dc5b),
	tint("jade", 0x73d37a),
	tint("mint", 0x6ae7bb),
	tint("cyan", 0x41d8ec),
	tint("azure", 0x5ea0fd),
	tint("indigo", 0x8985ff),
	tint("purple", 0xc87aff),
	tint("orchid", 0xee72d7),
	tint("rose", 0xfe678a),
	tint("apricot", 0xff9c75),
	tint("butter", 0xfde76d),
	tint("pear", 0xcae458),
	tint("grass", 0x90d553),
	tint("fern", 0x8be080),
	tint("emerald", 0x4eda6f),
	tint("lagoon", 0x4bcbf1),
	tint("lavender", 0xc69efa),
	tint("fuchsia", 0xef80ed),
	tint("raspberry", 0xfc54bc),
	tint("slate", 0x8591a4),
	tint("pearl", 0xe5e9f0),
	tint("vermilion", 0xf05447),
	tint("seafoam", 0x84f0bd),
	tint("aqua", 0x35e9bd),
	tint("ice", 0x81eeed),
	tint("ocean", 0x3b9ef7),
	tint("cobalt", 0x77a2fd),
	tint("denim", 0x727eee),
	tint("iris", 0xb0a2fb),
	tint("lilac", 0xe3a0fd),
	tint("blossom", 0xf599db),
	tint("blush", 0xff94b8),
	tint("crimson", 0xf3445b),
];

pub fn random_tint() -> Tint {
	let index = worker::js_sys::Math::random() * PALETTE.len() as f64;
	PALETTE[index as usize]
}

impl Tint {
	/// Accept one canonical URL spelling per palette color.
	pub fn from_hex(hex: &str) -> Option<Self> {
		if hex.len() != 6 || !hex.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) {
			return None;
		}
		let rgb = u32::from_str_radix(hex, 16).ok()?;
		PALETTE.iter().find(|tint| tint.rgb == rgb).copied()
	}
}

impl Default for Tint {
	fn default() -> Self {
		STEAM
	}
}

// Hue in turns, with red at both ends of the interval.
fn hue_chroma([r, g, b]: [f64; 3]) -> (f64, f64) {
	let max = r.max(g).max(b);
	let chroma = max - r.min(g).min(b);

	let hue = if chroma == 0.0 {
		0.0
	} else if max == r {
		((g - b) / chroma + 6.0) % 6.0
	} else if max == g {
		(b - r) / chroma + 2.0
	} else {
		(r - g) / chroma + 4.0
	};

	(hue / 6.0, chroma)
}

fn channels(rgb: u32) -> [f64; 3] {
	let [_, r, g, b] = rgb.to_be_bytes();
	[r, g, b].map(f64::from)
}

const MIN_CHROMA: f64 = 32.0;

fn nearest(rgb: u32) -> Tint {
	let source = channels(rgb);
	let (hue, chroma) = hue_chroma(source);
	let brightness = source.iter().sum::<f64>() / 3.0;
	let neutral = chroma < MIN_CHROMA;
	let mut best = STEAM;
	let mut closest = f64::INFINITY;

	for &tint in &PALETTE {
		let candidate = channels(tint.rgb);
		let (other_hue, other_chroma) = hue_chroma(candidate);
		if (other_chroma < MIN_CHROMA) != neutral {
			continue;
		}

		// For near-grays, hue is unstable. Compare brightness instead.
		let distance = if neutral {
			(brightness - candidate.iter().sum::<f64>() / 3.0).abs()
		} else {
			let delta = (hue - other_hue).abs();
			delta.min(1.0 - delta)
		};

		if distance < closest {
			closest = distance;
			best = tint;
		}
	}
	best
}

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

/// Pick the most prominent hue, falling back to the average for muted images.
pub fn image_tint(pixels: impl IntoIterator<Item = [u8; 4]>) -> Option<Tint> {
	let mut average = Bucket::default();
	let mut hues = [Bucket::default(); HUE_BUCKETS];

	for [r, g, b, alpha] in pixels {
		if alpha < 128 {
			continue;
		}

		let rgb = [r, g, b].map(f64::from);
		average.add(rgb, 1.0);

		let (hue, chroma) = hue_chroma(rgb);

		// Cubed so a small vivid area, like a logo, wins over a large dull background
		let bucket = (hue * HUE_BUCKETS as f64) as usize % HUE_BUCKETS;
		hues[bucket].add(rgb, (chroma / 255.0).powi(3));
	}

	if average.weight == 0.0 {
		return None;
	}

	let mut winner = average;
	let mut threshold = average.weight * MIN_COLORFULNESS;

	for bucket in hues {
		if bucket.weight > threshold {
			winner = bucket;
			threshold = bucket.weight;
		}
	}

	let [r, g, b] = winner.rgb.map(|channel| (channel / winner.weight).round() as u8);
	let rgb = u32::from_be_bytes([0, r, g, b]);

	Some(nearest(rgb))
}

/// Stable color for items that don't have a usable thumbnail
pub fn fallback_tint(creator_id: &str, item_id: &str) -> Tint {
	let hash = creator_id
		.encode_utf16()
		.chain([b':' as u16])
		.chain(item_id.encode_utf16())
		.fold(0u32, |hash, unit| (hash ^ u32::from(unit)).wrapping_mul(0x45d9f3b));

	nearest(hash >> 8)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn small_vivid_area_beats_dull_background() {
		let mut pixels = vec![[90, 90, 90, 255]; 95];
		pixels.extend([[250, 10, 10, 255]; 5]);

		assert_eq!(image_tint(pixels), Some(nearest(0xff0000)));
	}

	#[test]
	fn gray_images_use_neutral_tints() {
		assert_eq!(image_tint([[0, 0, 0, 255], [100, 100, 100, 255]]), Some(tint("slate", 0x8591a4)));
	}

	#[test]
	fn transparent_pixels_are_ignored() {
		assert_eq!(image_tint([[255, 0, 0, 0]]), None);
	}
}
