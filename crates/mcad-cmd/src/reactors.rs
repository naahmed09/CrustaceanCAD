//! Reactors (P9.8, partial): callbacks told when objects change, when a prompt or error comes
//! from the editor, and when a command starts and ends.
//!
//! Three topics: [`Topic::Object`] (objects inserted, modified or erased through the hub),
//! [`Topic::Editor`] (prompts, cancels and errors from typed input), and [`Topic::Command`]
//! (commands starting and ending). A subscriber lists the topics it wants and gets the events
//! for them, in the order they happened, in subscription order.
//!
//! Object events come only from changes made through [`Reactors::db_insert`],
//! [`Reactors::db_replace`] and [`Reactors::db_erase`]. A change made straight on the database
//! is not reported, so the host must go through the hub. Callbacks get the event and nothing else,
//! so they cannot change the drawing or the session while the hub is publishing. They must not
//! call back into the hub.
//!
//! Not done: LISP reactors (`vlr-*`), reactors for the drawing's own change sets, and
//! reactors that can veto a change.

use mcad_db::{Database, DbError, Handle, ObjectKind, ObjectRecord};

use crate::{Outcome, Session};

/// A change to an object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectEvent {
    /// The object was inserted.
    Inserted(Handle),
    /// The object's contents were replaced.
    Modified(Handle),
    /// The object was erased.
    Erased(Handle),
}

/// What reactors hear about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// An object changed.
    Object(ObjectEvent),
    /// The editor asked for more input, with this prompt.
    Prompt(String),
    /// The user cancelled the running command.
    Cancelled,
    /// An input failed, with this message.
    Error(String),
    /// A command started.
    CommandStarted(String),
    /// A command ended. `ok` is true when it finished without a cancel or an error.
    CommandEnded {
        /// The command name.
        name: String,
        /// Whether it finished normally.
        ok: bool,
    },
}

/// The topics a subscriber can listen to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    /// Object changes.
    Object,
    /// Prompts, cancels and errors from the editor.
    Editor,
    /// Commands starting and ending.
    Command,
}

impl Event {
    fn topic(&self) -> Topic {
        match self {
            Event::Object(_) => Topic::Object,
            Event::Prompt(_) | Event::Cancelled | Event::Error(_) => Topic::Editor,
            Event::CommandStarted(_) | Event::CommandEnded { .. } => Topic::Command,
        }
    }
}

/// Identifies a subscription, so it can be removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReactorId(u64);

struct Subscriber {
    id: ReactorId,
    topics: Vec<Topic>,
    callback: Box<dyn FnMut(&Event)>,
}

/// The reactor hub: subscriptions, and the calls that publish events.
#[derive(Default)]
pub struct Reactors {
    subs: Vec<Subscriber>,
    next: u64,
}

impl Reactors {
    /// An empty hub.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Subscribes `callback` to `topics`. It is called for each event on those topics.
    pub fn subscribe(
        &mut self,
        topics: &[Topic],
        callback: impl FnMut(&Event) + 'static,
    ) -> ReactorId {
        self.next += 1;
        let id = ReactorId(self.next);
        self.subs.push(Subscriber {
            id,
            topics: topics.to_vec(),
            callback: Box::new(callback),
        });
        id
    }

    /// Removes a subscription. Returns false when there is none with that id.
    pub fn remove(&mut self, id: ReactorId) -> bool {
        let before = self.subs.len();
        self.subs.retain(|s| s.id != id);
        self.subs.len() != before
    }

    /// The number of live subscriptions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.subs.len()
    }

    /// True when there are no subscriptions.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.subs.is_empty()
    }

    fn publish(&mut self, event: &Event) {
        let topic = event.topic();
        for sub in &mut self.subs {
            if sub.topics.contains(&topic) {
                (sub.callback)(event);
            }
        }
    }

    /// Inserts an object and reports it.
    ///
    /// # Errors
    ///
    /// Returns the database error, and reports nothing.
    pub fn db_insert(
        &mut self,
        db: &mut Database,
        kind: ObjectKind,
        owner: Option<Handle>,
    ) -> Result<Handle, DbError> {
        let h = db.insert(kind, owner)?;
        self.publish(&Event::Object(ObjectEvent::Inserted(h)));
        Ok(h)
    }

    /// Replaces an object's contents and reports it.
    ///
    /// # Errors
    ///
    /// Returns the database error, and reports nothing.
    pub fn db_replace(
        &mut self,
        db: &mut Database,
        h: Handle,
        kind: ObjectKind,
    ) -> Result<ObjectKind, DbError> {
        let old = db.replace_kind(h, kind)?;
        self.publish(&Event::Object(ObjectEvent::Modified(h)));
        Ok(old)
    }

    /// Erases an object and reports it.
    ///
    /// # Errors
    ///
    /// Returns the database error, and reports nothing.
    pub fn db_erase(&mut self, db: &mut Database, h: Handle) -> Result<ObjectRecord, DbError> {
        let rec = db.erase(h)?;
        self.publish(&Event::Object(ObjectEvent::Erased(h)));
        Ok(rec)
    }

    /// Types one line into the session and reports what happened: a start, a prompt, a cancel or
    /// an error, and the end of the command. Returns the session's outcome unchanged.
    pub fn input(&mut self, session: &mut Session, line: &str) -> Outcome {
        let before_active = session.active_command().map(str::to_string);
        let starts_before = session.command_count();
        let outcome = session.input(line);
        let started = session.command_count() > starts_before;
        if started {
            if let Some(name) = session.last_command().map(str::to_string) {
                self.publish(&Event::CommandStarted(name));
            }
        }
        match &outcome {
            Outcome::Ask(prompt) => self.publish(&Event::Prompt(prompt.clone())),
            Outcome::Cancelled => self.publish(&Event::Cancelled),
            Outcome::Error(msg) => self.publish(&Event::Error(msg.clone())),
            Outcome::Done => {}
        }
        let ended_name = if started {
            session.last_command().map(str::to_string)
        } else {
            before_active
        };
        if let Some(name) = ended_name {
            if session.active_command().is_none() {
                let ok = matches!(outcome, Outcome::Done);
                self.publish(&Event::CommandEnded { name, ok });
            }
        }
        outcome
    }
}
