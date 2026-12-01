//! The service's side of 0741's words that change something: `jocasta note`, `remind`, `inbox done`, `worklog`,
//! `review big-picture` and `lesson`. Each runs the boss tool's own function, after his Allow: any process of his user
//! can run `jocasta`, a pane's agent too, so a change asks him first, as `jocasta thread send` does (0544). What can be
//! checked without him is checked before he is asked. A lesson's Allow box, with its text, is its one question.

use serde_json::Value;

use crate::frontier::server::allow::Confirmation;
use crate::frontier::server::day::parse_when;
use crate::frontier::server::tools::{Args, Lesson, Tools};
use crate::frontier::server::wording::{Door, asker};
use crate::shared::errors::{Error, Result};

impl Tools {
	/// His Allow for a word, worded for his terminal; `nothing` says what stays as it was when he denies.
	async fn allowed(&self, message: String, detail: String, nothing: &str) -> Result<()> {
		self.c.allow.ask(&Confirmation { message, detail }, nothing, Door::Cli).await?;
		Ok(())
	}

	/// `jocasta note <project> "<text>"`: the boss's `note`.
	pub(crate) async fn note_word(&self, args: &Args<'_>) -> Result<String> {
		let project = self.c.places.find(&args.text("project")?)?;
		let text = args.text("text")?;
		self.allowed(
			format!("File this note into {}'s next work?", project.name),
			format!("{} asks to add it to the inbox:\n\n{}", asker(Door::Cli, "note"), text.trim()),
			"nothing was filed",
		)
		.await?;
		self.note(args)
	}

	/// `jocasta remind "<text>" --at <time> [--project <p>]`: the boss's `remind`; a time that isn't one is refused
	/// before he is asked.
	pub(crate) async fn remind_word(&self, args: &Args<'_>) -> Result<String> {
		let at = args.text("at")?;
		parse_when(&at, self.c.day.now_ms()).map_err(|error| Error::user(format!("remind: {error}")))?;
		let project = args.optional("project").map(|name| self.c.places.find(&name)).transpose()?;
		let of = project.map_or_else(String::new, |project| format!(" of {}", project.name));
		self.allowed(
			format!("Remind you at {}?", at.trim()),
			format!("{} asks to file this reminder{of}:\n\n{}", asker(Door::Cli, "remind"), args.text("text")?.trim()),
			"no reminder was set",
		)
		.await?;
		self.remind(args)
	}

	/// `jocasta inbox done <id>`: the boss's `inbox_done`; an id that isn't open is refused without asking.
	pub(crate) async fn inbox_done_word(&self, args: &Args<'_>) -> Result<String> {
		let id = args.count("id").as_ref().and_then(Value::as_i64);
		let item = match id {
			Some(id) => self.c.day.inbox(|inbox| inbox.get(id))?,
			None => None,
		};
		if let Some(item) = item.filter(|item| item.done_at.is_none()) {
			self.allowed(
				format!("Mark inbox item {} done?", item.id),
				format!("{} asks to mark it done:\n\n{}", asker(Door::Cli, "inbox done"), item.text),
				"nothing was marked done",
			)
			.await?;
		}
		self.inbox_done(args)
	}

	/// `jocasta worklog [--project <p>] [--date YYYY-MM-DD]`: the boss's `worklog`.
	pub(crate) async fn worklog_word(&self, args: &Args<'_>) -> Result<String> {
		let project = args.optional("project").map(|name| self.c.places.find(&name)).transpose()?;
		let day = args.optional("date").unwrap_or_else(|| "today".to_owned());
		let of = project.map_or_else(|| "every project".to_owned(), |project| project.name);
		self.allowed(
			format!("Write your worklog for {day}?"),
			format!(
				"{} asks to write the worklog of {of}; entries you edited stay as you left them.",
				asker(Door::Cli, "worklog")
			),
			"the worklog wasn't written",
		)
		.await?;
		self.worklog(args).await
	}

	/// `jocasta review big-picture <project>`: the boss's `big_picture_review`.
	pub(crate) async fn big_picture_word(&self, args: &Args<'_>) -> Result<String> {
		let project = self.c.places.find(&args.text("project")?)?;
		self.allowed(
			format!("Start {}'s big-picture review?", project.name),
			format!(
				"{} asks to start a read-only review of everything merged into {}'s trunk in the past 7 days. It runs a model, and its result comes to the boss as an [event].",
				asker(Door::Cli, "review big-picture"),
				project.name
			),
			"no review was started",
		)
		.await?;
		self.big_picture_review(args).await
	}

	/// `jocasta lesson <project> --title … --when … --rule …`: the boss's `lesson`, whose Allow box shows its text.
	pub(crate) async fn lesson_word(&self, args: &Args<'_>) -> Result<String> {
		let project = self.c.places.find(&args.text("project")?)?;
		let lesson = Lesson {
			title: args.text("title")?,
			applies_when: args.text("applies_when")?,
			rule: args.text("rule")?,
			source: args.optional("source"),
			retire_when: args.optional("retire_when"),
		};
		self.lesson(&project, &lesson, Door::Cli).await
	}
}
