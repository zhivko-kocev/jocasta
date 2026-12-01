//! 0732's live theme: the palette in use follows the palette file when its modification time changes. Its own test
//! binary, because the palette in use is process-wide.

use std::time::{Duration, SystemTime};

use jocasta::frontier::tui::{PaletteFile, palette};
use ratatui::style::Color;

#[test]
fn polling_loads_a_rewritten_palette_file_and_only_then() {
	let dir = jocasta::shared::testing::temp_dir("palette-live");
	let path = dir.path().join("palette.json");
	let write = |text: &str, secs: u64| {
		std::fs::write(&path, text).unwrap();
		let file = std::fs::File::options().write(true).open(&path).unwrap();
		file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
	};
	write(r##"{"colors": {"bg-0": "#2e3440"}}"##, 1_000);
	let before = *palette();
	let mut watch = PaletteFile::new(path.clone());
	assert!(!watch.poll());
	assert_eq!(*palette(), before, "nothing changed, nothing loaded");
	write(r##"{"colors": {"bg-0": "#101010"}}"##, 2_000);
	assert!(watch.poll());
	assert_eq!(palette().bg0, Color::Rgb(0x10, 0x10, 0x10));
	assert!(!watch.poll());
}
