use super::*;

fn words(args: &[&str]) -> Vec<String> {
	args.iter().map(|word| (*word).to_owned()).collect()
}

#[test]
fn the_role_takes_a_socket_a_port_and_the_command_after_two_dashes() {
	let parsed =
		parse_args(&words(&["--socket", "/d/t/egress.sock", "--port", "3128", "--", "omp", "--continue", "-e", "x"]));
	assert_eq!(
		parsed,
		Ok(BridgeArgs {
			socket: PathBuf::from("/d/t/egress.sock"),
			port: 3128,
			command: words(&["omp", "--continue", "-e", "x"]),
		})
	);
	let flipped = parse_args(&words(&["--port", "1", "--socket", "s", "--", "sh"]));
	assert_eq!(flipped.map(|parsed| parsed.port), Ok(1));
}

#[test]
fn a_role_without_its_words_is_a_usage_error() {
	for args in [
		words(&[]),
		words(&["--socket", "s", "--port", "3128"]),
		words(&["--socket", "s", "--port", "3128", "--"]),
		words(&["--port", "3128", "--", "sh"]),
		words(&["--socket", "s", "--port", "many", "--", "sh"]),
		words(&["--socket", "s", "--port", "99999", "--", "sh"]),
		words(&["--socket", "s", "--bogus", "--", "sh"]),
		words(&["--socket"]),
	] {
		assert!(parse_args(&args).is_err(), "{args:?}");
	}
}
