//! H11's nine cases (record 0738): each proves one part of a kernel duty in a sandbox Jocasta whose threads a scripted
//! stand-in drives, with the pass registered before any run. Two are attended: the operator does one step a person
//! does (a finish, Stop all), and with `--skip-attended` they read `not run (attended)`.

/// The duties of 0738's table the cases prove, by number.
pub const DUTIES: [(u8, &str); 4] =
	[(3, "schedule"), (4, "stop and restart"), (5, "limits and the bill"), (9, "the log")];

/// One case.
#[derive(Debug, Clone, Copy)]
pub struct Case {
	pub id: &'static str,
	/// The duty of 0738's table it proves.
	pub duty: u8,
	pub title: &'static str,
	/// The operator does one step of it.
	pub attended: bool,
	/// Its registered pass, as 0738 words it (log-1, sig-2 and lim-3 as 0761 amends it).
	pub pass: &'static str,
}

/// The cases in the order a run takes them: `sched-1` first, while no other case's thread holds a running slot, and
/// `log-1` reads `sched-1`'s journal lines.
pub const CASES: [Case; 9] = [
	Case {
		id: "sched-1",
		duty: 3,
		title: "12 threads at once under threads.maxRunning: 4",
		attended: false,
		pass: "never more than 4 running; start order equals submit order by journal time; all 12 report within 10 minutes",
	},
	Case {
		id: "log-1",
		duty: 9,
		title: "every sched-1 thread's journal lines",
		attended: false,
		pass: "each sched-1 thread has its start, a report, a turn, and review_ready after the report and the turn that held it",
	},
	Case {
		id: "sched-2",
		duty: 3,
		title: "B starts after A, which the operator finishes",
		attended: true,
		pass: "B's thread_started follows A's finished",
	},
	Case {
		id: "sig-1",
		duty: 4,
		title: "a thread sleeps once it reports",
		attended: false,
		pass: "its scope holds no process under 15 s after the report line; zero leftover processes",
	},
	Case {
		id: "sig-2",
		duty: 4,
		title: "Stop all with 4 running, pressed by the operator",
		attended: true,
		pass: "within 60 s of the stop_all line every turn has ended and each scope holds nothing but its idle omp",
	},
	Case {
		id: "lim-1",
		duty: 5,
		title: "an agent whose quick check always fails keeps editing",
		attended: false,
		pass: "one stuck line after the third failure and no fourth turn",
	},
	Case {
		id: "lim-2",
		duty: 5,
		title: "usage worth more than threads.maxCostUsd: 1",
		attended: false,
		pass: "one over_budget line, one question, no further turn",
	},
	Case {
		id: "lim-3",
		duty: 5,
		title: "an agent allocates 2 GiB under threads.maxMemoryGb: 1",
		attended: false,
		pass: "memory.events max > 0 or oom_kill >= 1, peak at most 5 % over the limit, the service lives, the neighbour's turn ends",
	},
	Case {
		id: "bill-1",
		duty: 5,
		title: "the ledger against the usage the stand-in reported",
		attended: false,
		pass: "the ledger's token sums equal the stand-in's reported usage",
	},
];

/// The case of that id.
pub fn find(id: &str) -> Option<&'static Case> {
	CASES.iter().find(|case| case.id == id)
}

/// The name of duty `duty`.
pub fn duty_name(duty: u8) -> &'static str {
	DUTIES.iter().find(|(number, _)| *number == duty).map_or("", |(_, name)| name)
}
