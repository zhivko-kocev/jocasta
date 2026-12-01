//! `tui`'s tests: the column math and wrapping the TypeScript's `ask/view.test.ts` checked, the lines drawn into a
//! ratatui buffer, and the palette file.

use super::*;

/// The rows of `buf` as text: a wide character's covered cell skipped, trailing blanks dropped.
pub(crate) fn buffer_rows(buf: &Buffer) -> Vec<String> {
	let width = usize::from(buf.area.width);
	(0..buf.area.height)
		.map(|y| {
			let mut row = String::new();
			let mut x = 0;
			while x < width {
				let symbol = buf[(u16::try_from(x).unwrap_or(0), y)].symbol();
				row.push_str(symbol);
				x += columns(symbol).max(1);
			}
			row.trim_end().to_string()
		})
		.collect()
}

/// `lines` drawn into a `width` × `height` test terminal, as rows of text.
pub(crate) fn draw_rows(lines: &[Line], width: u16, height: u16) -> Vec<String> {
	let mut buf = Buffer::empty(Rect::new(0, 0, width, height));
	let area = buf.area;
	render_lines(&mut buf, area, lines);
	buffer_rows(&buf)
}

#[test]
fn wrap_keeps_words_whole_within_the_width_and_splits_a_word_longer_than_the_line_keeping_every_character() {
	assert_eq!(wrap("one two three four", 9), ["one two", "three", "four"]);
	let path = "D:\\work\\acme\\.jocasta\\worktrees\\acme-api-export-retry-backoff-with-jitter";
	let lines = wrap(&format!("asks to delete {path}"), 30);
	assert!(lines.iter().all(|l| columns(l) <= 30));
	assert_eq!(lines.join("").replace(' ', ""), format!("askstodelete{path}"));
	// Wide characters count two columns each.
	let wide = wrap("修复导出重试的退避逻辑", 8);
	assert!(wide.iter().all(|l| columns(l) <= 8));
	assert_eq!(wide.join(""), "修复导出重试的退避逻辑");
}

#[test]
fn columns_count_wide_characters_twice_and_cut_ends_in_an_ellipsis() {
	assert_eq!(columns("abc"), 3);
	assert_eq!(columns("修复"), 4);
	assert_eq!(cut("hello", 5), "hello");
	assert_eq!(cut("hello world", 6), "hello…");
	assert_eq!(cut("hello", 1), "…");
	assert_eq!(cut("hello", 0), "");
	// A wide character never splits: five columns of "修" leave two wide ones and the ellipsis.
	assert_eq!(cut("修复导出", 6), "修复…");
	assert_eq!(cut("修复导出", 5), "修复…");
	assert_eq!(cut("修复导出", 8), "修复导出");
}

#[test]
fn fit_cuts_a_line_to_its_width_across_segments() {
	let line = vec![Segment::new("abcd", TOKYO_NIGHT.fg), Segment::new("efgh", TOKYO_NIGHT.red).bold()];
	let fitted = fit(&line, 6);
	assert_eq!(fitted.iter().map(|s| s.text.as_str()).collect::<String>(), "abcde…");
	assert_eq!(fitted[1].text, "e…");
	assert!(fitted[1].bold);
	assert_eq!(line_columns(&fit(&line, 5)), 5);
	assert!(fit(&line, 0).is_empty());
}

#[test]
fn combining_marks_stay_with_their_base_when_a_word_is_split() {
	let pieces = wrap("e\u{301}e\u{301}e\u{301}", 2);
	assert_eq!(pieces, ["e\u{301}e\u{301}", "e\u{301}"]);
}

#[test]
fn render_lines_draws_each_line_a_row_in_its_colours_and_clips_at_the_edge() {
	let lines: Vec<Line> = vec![
		vec![Segment::new("ab", TOKYO_NIGHT.red).bold(), Segment::plain("cd").on(TOKYO_NIGHT.bg2)],
		vec![],
		vec![Segment::plain("修复导出")],
		vec![Segment::plain("dropped")],
	];
	let mut buf = Buffer::empty(Rect::new(0, 0, 6, 3));
	let area = buf.area;
	render_lines(&mut buf, area, &lines);
	assert_eq!(buffer_rows(&buf), ["abcd", "", "修复导"]);
	assert_eq!(buf[(0, 0)].fg, TOKYO_NIGHT.red);
	assert!(buf[(0, 0)].modifier.contains(Modifier::BOLD));
	assert_eq!(buf[(0, 0)].bg, TOKYO_NIGHT.bg0);
	assert_eq!(buf[(2, 0)].fg, TOKYO_NIGHT.fg);
	assert_eq!(buf[(2, 0)].bg, TOKYO_NIGHT.bg2);
	assert_eq!(buf[(5, 1)].bg, TOKYO_NIGHT.bg0);
}

#[test]
fn the_palette_file_replaces_valid_colours_by_name_and_keeps_the_rest() {
	let file = serde_json::json!({
		"ompTheme": "dark-terminal",
		"colors": {"bg-0": "#2e3440", "red": "#BF616A", "orange": "#d08770", "blue": "nope", "green": "#a3be8", "pink": "#ff00ff"}
	});
	let palette = apply_colours(&palette_colours(&file));
	assert_eq!(palette.bg0, Color::Rgb(0x2e, 0x34, 0x40));
	assert_eq!(palette.red, Color::Rgb(0xbf, 0x61, 0x6a));
	assert_eq!(palette.orange, Color::Rgb(0xd0, 0x87, 0x70));
	assert_eq!(palette.blue, TOKYO_NIGHT.blue);
	assert_eq!(palette.green, TOKYO_NIGHT.green);
	assert_eq!(palette.fg, TOKYO_NIGHT.fg);
}

#[test]
fn no_colours_mean_tokyo_night_and_the_font_is_a_plain_family_name() {
	for file in [serde_json::json!([1]), serde_json::json!({"colors": "x"}), serde_json::json!({})] {
		assert_eq!(apply_colours(&palette_colours(&file)), TOKYO_NIGHT);
		assert_eq!(palette_font(&file), None);
	}
	assert_eq!(palette(), &TOKYO_NIGHT);
	assert_eq!(font_family(), None);
	let font = |name: &str| palette_font(&serde_json::json!({ "font": name }));
	assert_eq!(font(" JetBrainsMono Nerd Font ").as_deref(), Some("JetBrainsMono Nerd Font"));
	for bad in ["", "  ", "a\nb", &"x".repeat(101)] {
		assert_eq!(font(bad), None, "{bad:?}");
	}
}

#[test]
fn strip_ansi_removes_colour_codes_and_title_sequences_but_keeps_text() {
	assert_eq!(strip_ansi("a\u{1b}[31mred\u{1b}[0m b"), "ared b");
	assert_eq!(strip_ansi("x\u{1b}]0;title\u{7}y\u{1b}]8;;u\u{1b}\\z"), "xyz");
	assert_eq!(strip_ansi("plain 修复"), "plain 修复");
}

/// The WCAG contrast ratio of two colours (relative luminance of sRGB).
fn contrast(a: Color, b: Color) -> f64 {
	fn luminance(colour: Color) -> f64 {
		let Color::Rgb(r, g, b) = colour else { panic!("a palette colour is RGB: {colour:?}") };
		let linear = |c: u8| {
			let c = f64::from(c) / 255.0;
			if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
		};
		0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
	}
	let (high, low) = (luminance(a).max(luminance(b)), luminance(a).min(luminance(b)));
	(high + 0.05) / (low + 0.05)
}

/// The palettes the product ships: the built-in one (a palette file only replaces its colours, and ultron checks the
/// ones it writes with this rule).
fn shipped() -> [(&'static str, Palette); 1] {
	[("tokyo-night", TOKYO_NIGHT)]
}

#[test]
fn every_shipped_palette_keeps_text_readable_on_its_grounds_0732() {
	// docs/design.md: 4.5 for the two text colours, 3.0 for the quiet text and comments.
	for (name, p) in shipped() {
		for (ground, bg) in [("bg-0", p.bg0), ("bg-1", p.bg1), ("bg-2", p.bg2)] {
			for (colour, fg, least) in
				[("fg", p.fg, 4.5), ("fg-2", p.fg2, 4.5), ("fg-3", p.fg3, 3.0), ("comment", p.comment, 3.0)]
			{
				let ratio = contrast(fg, bg);
				assert!(ratio >= least, "{name}: {colour} on {ground} is {ratio:.2}, under {least}");
			}
		}
	}
}

#[test]
fn a_palette_file_is_read_again_only_when_its_modification_time_changed() {
	let dir = crate::shared::testing::temp_dir("palette-watch");
	let path = dir.path().join("palette.json");
	let at = |secs| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs);
	let write = |text: &str, secs| {
		std::fs::write(&path, text).unwrap();
		std::fs::File::options().write(true).open(&path).unwrap().set_modified(at(secs)).unwrap();
	};
	write(r##"{"colors": {"bg-0": "#2e3440"}}"##, 1_000);
	let mut watch = PaletteFile::new(path.clone());
	assert!(!watch.changed(), "the file as it was when the watch began");
	write(r##"{"colors": {"bg-0": "#101010"}}"##, 2_000);
	assert!(watch.changed());
	assert_eq!(read_look(&path).0.bg0, Color::Rgb(0x10, 0x10, 0x10));
	assert!(!watch.changed(), "the same time again");
	std::fs::remove_file(&path).unwrap();
	assert!(watch.changed(), "a file removed");
	assert_eq!(read_look(&path).0, TOKYO_NIGHT);
	assert!(!watch.changed());
}

/// A cell colour as CSS; `None` for the terminal's own default.
fn css(colour: ratatui::style::Color) -> Option<String> {
	use ratatui::style::Color;
	match colour {
		Color::Rgb(r, g, b) => Some(format!("#{r:02x}{g:02x}{b:02x}")),
		Color::Reset => None,
		other => Some(format!("{other}")),
	}
}

/// `buf` as one HTML `<pre>` where each run of cells with the same style is a coloured span (0736).
pub(crate) fn buffer_html(buf: &Buffer) -> String {
	use ratatui::style::Modifier;
	let width = usize::from(buf.area.width);
	let mut out = String::from("<pre class=\"shot\">");
	for y in 0..buf.area.height {
		let mut run: Option<(String, String)> = None;
		let mut x = 0;
		while x < width {
			let cell = &buf[(u16::try_from(x).unwrap_or(0), y)];
			let mut fg = css(cell.fg);
			let mut bg = css(cell.bg);
			if cell.modifier.contains(Modifier::REVERSED) {
				std::mem::swap(&mut fg, &mut bg);
			}
			let mut style = String::new();
			if let Some(fg) = fg {
				style.push_str(&format!("color:{fg};"));
			}
			if let Some(bg) = bg {
				style.push_str(&format!("background:{bg};"));
			}
			if cell.modifier.contains(Modifier::BOLD) {
				style.push_str("font-weight:bold;");
			}
			if cell.modifier.contains(Modifier::DIM) {
				style.push_str("opacity:.6;");
			}
			if cell.modifier.contains(Modifier::UNDERLINED) {
				style.push_str("text-decoration:underline;");
			}
			let symbol = cell.symbol().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
			match &mut run {
				Some((current, text)) if *current == style => text.push_str(&symbol),
				_ => {
					if let Some((current, text)) = run.take() {
						out.push_str(&format!("<span style=\"{current}\">{text}</span>"));
					}
					run = Some((style, symbol));
				}
			}
			x += columns(cell.symbol()).max(1);
		}
		if let Some((current, text)) = run {
			out.push_str(&format!("<span style=\"{current}\">{text}</span>"));
		}
		out.push('\n');
	}
	out.push_str("</pre>\n");
	out
}

/// Writes `buf` as `<shots dir>/<name>.html` (0736).
pub(crate) fn write_shot(buf: &Buffer, name: &str) {
	let dir = crate::shared::testing::shots_dir();
	std::fs::create_dir_all(&dir).expect("the shots folder");
	std::fs::write(dir.join(format!("{name}.html")), buffer_html(buf)).expect("the shot is written");
}

/// `lines` drawn into a `width` × `height` terminal and written as a shot (0736).
pub(crate) fn shoot_lines(lines: &[Line], width: u16, height: u16, name: &str) {
	let mut buf = Buffer::empty(Rect::new(0, 0, width, height));
	let area = buf.area;
	render_lines(&mut buf, area, lines);
	write_shot(&buf, name);
}

#[test]
fn a_shot_html_groups_equal_cells_into_one_span_escapes_text_and_marks_bold_and_dim() {
	use ratatui::style::{Color, Modifier, Style};
	let mut buf = Buffer::empty(Rect::new(0, 0, 6, 2));
	buf.set_string(0, 0, "a<b", Style::new().fg(Color::Rgb(1, 2, 3)));
	buf.set_string(3, 0, "&", Style::new().fg(Color::Rgb(1, 2, 3)).add_modifier(Modifier::BOLD));
	let html = buffer_html(&buf);
	assert!(html.contains("<span style=\"color:#010203;\">a&lt;b</span>"), "{html}");
	assert!(html.contains("font-weight:bold;\">&amp;</span>"), "{html}");
	assert_eq!(html, buffer_html(&buf), "the same buffer, the same bytes");
}
