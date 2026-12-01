use super::*;
use crate::shared::testing::temp_dir;

const SHIPPED: &str = "allow:\n  - api.anthropic.com\n  - \"*.githubusercontent.com\"\n  - Crates.io.\n";

fn list(own: Option<&str>) -> Allowlist {
	let texts = [("shipped", SHIPPED)].into_iter().chain(own.map(|text| ("own", text)));
	Lists::from_texts(texts).all
}

fn line(host: &str, up: u64, down: u64) -> EgressLine {
	EgressLine { at: 7, host: host.to_owned(), port: 443, up, down, ms: 12 }
}

#[test]
fn an_exact_name_is_allowed_whatever_its_case_or_trailing_dot() {
	let list = list(None);
	assert!(list.allows("api.anthropic.com"));
	assert!(list.allows("API.Anthropic.com."));
	assert!(list.allows("crates.io"));
	assert!(!list.allows("anthropic.com"));
	assert!(!list.allows("evil-api.anthropic.com.example.org"));
}

#[test]
fn a_star_pattern_allows_every_host_under_the_domain_at_any_depth_but_not_the_domain_itself() {
	let list = list(None);
	assert!(list.allows("raw.githubusercontent.com"));
	assert!(list.allows("a.b.githubusercontent.com"));
	assert!(!list.allows("githubusercontent.com"));
	assert!(!list.allows("notgithubusercontent.com"));
}

#[test]
fn his_own_file_adds_to_the_shipped_list_and_a_file_that_doesnt_parse_adds_nothing() {
	assert!(!list(None).allows("registry.example.org"));
	let own = "allow:\n  - registry.example.org\n  - \"*.example.net\"\n";
	let with = list(Some(own));
	assert!(with.allows("registry.example.org"));
	assert!(with.allows("x.example.net"));
	assert!(with.allows("api.anthropic.com"), "the shipped entries stay");
	assert_eq!(list(Some("allow: [unclosed")), list(None));
	assert_eq!(list(Some("other: 1\n")), list(None));
}

#[test]
fn the_list_is_read_from_the_shipped_config_and_his_config_folder() {
	let jocasta = crate::shared::testing::temp_jocasta();
	let own = crate::shared::paths::config_dir().join(EGRESS_FILE);
	std::fs::create_dir_all(own.parent().unwrap()).unwrap();
	std::fs::write(&own, "allow:\n  - mine.example.org\nmodel:\n  - llm.example.org\n").unwrap();
	let list = Allowlist::load();
	assert!(list.allows("mine.example.org"));
	assert!(list.allows("api.anthropic.com"), "the repo's config/egress.yml is the shipped list");
	assert!(list.allows("llm.example.org"), "a model host is one a fenced thread passes too");
	// The model providers alone (0742): the shipped ones and his, never the rest of the list.
	let model = Lists::load().model;
	assert!(model.allows("api.anthropic.com") && model.allows("llm.example.org"));
	assert!(!model.allows("github.com") && !model.allows("mine.example.org"));
	drop(jocasta);
}

#[test]
fn a_log_line_is_one_json_object_with_the_six_fields_and_reads_back() {
	let text = serde_json::to_string(&line("example.org", 120, 3400)).unwrap();
	assert_eq!(text, r#"{"at":7,"host":"example.org","port":443,"up":120,"down":3400,"ms":12}"#);
	let dir = temp_dir("egress-log");
	let file = dir.path().join("egress.jsonl");
	std::fs::write(&file, format!("{text}\nnot json\n{text}\n")).unwrap();
	assert_eq!(read_log(&file), vec![line("example.org", 120, 3400); 2]);
	assert!(read_log(&dir.path().join("none.jsonl")).is_empty());
}

#[test]
fn the_hosts_are_counted_with_their_bytes_and_the_ones_off_the_list_come_first_marked_new() {
	let lines = [
		line("api.anthropic.com", 1000, 2000),
		line("Example.org", 10, 20),
		line("api.anthropic.com", 24, 48),
		line("raw.githubusercontent.com", 1, 1),
	];
	let uses = host_uses(&lines, &list(None));
	let hosts: Vec<&str> = uses.iter().map(|host| host.host.as_str()).collect();
	assert_eq!(hosts, ["example.org", "api.anthropic.com", "raw.githubusercontent.com"]);
	assert_eq!(uses[0], HostUse { host: "example.org".into(), connections: 1, up: 10, down: 20, new: true });
	assert_eq!(uses[1], HostUse { host: "api.anthropic.com".into(), connections: 2, up: 1024, down: 2048, new: false });
	assert!(!uses[2].new);
}

#[test]
fn the_network_section_has_a_row_per_host_with_connections_and_bytes_and_new_on_a_host_off_the_list() {
	let lines = [line("api.anthropic.com", 1024, 2048), line("example.org", 5, 0), line("api.anthropic.com", 0, 0)];
	let Some(Section::Facts { heading, rows }) = network_section(&host_uses(&lines, &list(None))) else {
		panic!("a facts section")
	};
	assert_eq!(heading.as_deref(), Some("Network"));
	let rows: Vec<(&str, &str)> = rows.iter().map(|row| (row.label.as_str(), row.value.as_str())).collect();
	assert_eq!(
		rows,
		[
			("example.org", "new · 1 connection · 5 B up · 0 B down"),
			("api.anthropic.com", "2 connections · 1.0 KB up · 2.0 KB down"),
		]
	);
	assert_eq!(network_section(&[]), None);
}

#[test]
fn a_thread_that_reached_nothing_has_no_network_section_and_one_with_a_log_has_it() {
	let dir = temp_dir("egress-section");
	let file = dir.path().join("egress.jsonl");
	assert_eq!(network_of(&file, &list(None)), None);
	std::fs::write(&file, format!("{}\n", serde_json::to_string(&line("example.org", 1, 2)).unwrap())).unwrap();
	assert!(network_of(&file, &list(None)).is_some());
}

#[test]
fn allowing_a_host_adds_it_after_the_last_item_of_his_list_and_keeps_his_comments_and_indent() {
	let text = "# my hosts\nallow:\n    - a.example.org  # build\n    # old\n    - b.example.org\n\nother: 1\n";
	let next = with_host(text, "New.Example.org.").unwrap();
	assert_eq!(
		next,
		"# my hosts\nallow:\n    - a.example.org  # build\n    # old\n    - b.example.org\n    - new.example.org\n\nother: 1\n"
	);
	assert_eq!(with_host(&next, "new.example.org").unwrap(), next, "a host that is there changes nothing");
	assert_eq!(
		with_host("allow:\n  - \"A.example.org\"\n", "a.example.org").unwrap(),
		"allow:\n  - \"A.example.org\"\n"
	);
}

#[test]
fn allowing_a_host_makes_the_key_when_the_file_has_none_and_adds_to_a_flow_list() {
	assert_eq!(with_host("", "a.example.org").unwrap(), "allow:\n  - a.example.org\n");
	assert_eq!(
		with_host("# only a comment\n", "a.example.org").unwrap(),
		"# only a comment\nallow:\n  - a.example.org\n"
	);
	assert_eq!(with_host("allow: []  # none\n", "a.example.org").unwrap(), "allow: [a.example.org]  # none\n");
	assert_eq!(
		with_host("allow: [x.example.org]\n", "a.example.org").unwrap(),
		"allow: [x.example.org, a.example.org]\n"
	);
	assert_eq!(with_host("allow:\n", "::1").unwrap(), "allow:\n  - \"::1\"\n");
	assert!(with_host("allow: everything\n", "a.example.org").is_err());
}

#[test]
fn allow_host_writes_his_file_made_when_missing_and_refuses_a_name_that_is_no_host() {
	let dir = temp_dir("egress-allow");
	let file = dir.path().join("config").join("egress.yml");
	allow_host(&file, "a.example.org").unwrap();
	allow_host(&file, "b.example.org").unwrap();
	let text = std::fs::read_to_string(&file).unwrap();
	assert_eq!(text, "allow:\n  - a.example.org\n  - b.example.org\n");
	let list = Lists::from_texts([("his", text.as_str())]).all;
	assert!(list.allows("a.example.org") && list.allows("b.example.org"));
	assert!(allow_host(&file, "bad host\nallow: x").is_err());
	assert!(allow_host(&file, "").is_err());
	assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
}
