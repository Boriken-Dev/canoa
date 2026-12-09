//! What a tool is: a name, a description, the arguments struct its schema comes from, whether it only reads, and the work.

use std::rc::Rc;

use guatiao::{FromValue, Schema, ToValue};
use serde::Serialize;

use super::model::Obj;
use super::typed;
use crate::text::Said;

/// What a tool does to the person's things. The host's permissions and the question put to the person both go by this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Reads and changes nothing: answered when the host's grant allows the provider.
    Read,
    /// Changes a document or mailbox, or opens a form for the person: the person is asked first, each call.
    Write,
    /// Sends something to other people: the person is asked first, each call, and told so.
    Send,
}

impl Access {
    /// Whether the person is asked before the tool runs.
    #[must_use]
    pub const fn asks(self) -> bool {
        !matches!(self, Self::Read)
    }
}

/// A call parsed and ready: what to show the person if it is a write, and the work.
pub struct Prepared {
    /// What the person is shown for a write: what would change, in words. It may read the application to say it.
    pub summary: Box<dyn FnOnce(&Obj) -> Said>,
    /// Does the work and answers JSON text.
    pub run: Work,
}

/// The work of a call: reads or changes the application and answers JSON text.
pub type Work = Box<dyn FnOnce(&Obj) -> Result<String, String>>;

type Prepare = Box<dyn Fn(&str) -> Result<Prepared, String>>;

/// One tool of an Office application's provider.
pub struct Tool {
    /// The name the agent calls it by.
    pub name: &'static str,
    /// What it does, for the agent.
    pub description: &'static str,
    /// Whether it reads or writes.
    pub access: Access,
    schema: serde_json::Value,
    prepare: Prepare,
}

impl core::fmt::Debug for Tool {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Tool")
            .field("name", &self.name)
            .field("access", &self.access)
            .finish_non_exhaustive()
    }
}

impl Tool {
    /// A tool whose arguments are an `A` and whose answer is an `R`. `summary` says in words what a call would do, for the question
    /// a write puts to the person.
    ///
    /// # Panics
    ///
    /// When `A`'s schema cannot be written, which a test of the catalog finds.
    #[must_use]
    pub fn new<A, R>(
        name: &'static str,
        description: &'static str,
        access: Access,
        summary: fn(&Obj, &A) -> Said,
        run: fn(&Obj, &A) -> Result<R, String>,
    ) -> Self
    where
        A: FromValue + Schema + 'static,
        R: ToValue + 'static,
    {
        let schema = typed::schema_of::<A>().unwrap_or_else(|why| panic!("{name}: {why}"));
        Self {
            name,
            description,
            access,
            schema,
            prepare: Box::new(move |text| {
                let args = Rc::new(typed::from_object::<A>(text)?);
                let for_summary = Rc::clone(&args);
                Ok(Prepared {
                    summary: Box::new(move |app| summary(app, &for_summary)),
                    run: Box::new(move |app| typed::to_json(&run(app, &args)?)),
                })
            }),
        }
    }

    /// Reads `arguments` (JSON text) and readies the call.
    ///
    /// # Errors
    ///
    /// Why the arguments do not fit, naming the member.
    pub fn prepare(&self, arguments: &str) -> Result<Prepared, String> {
        (self.prepare)(arguments)
    }

    /// The tool as `tools/list` gives it: name, description, input schema and what it does to the person's things.
    #[must_use]
    pub fn listing(&self) -> Listing<'_> {
        Listing {
            name: self.name,
            description: self.description,
            input_schema: &self.schema,
            annotations: Annotations {
                read_only_hint: self.access == Access::Read,
                destructive_hint: false,
                open_world_hint: self.access == Access::Send,
            },
        }
    }
}

/// A tool as `tools/list` gives it.
#[derive(Debug, Serialize)]
pub struct Listing<'a> {
    name: &'static str,
    description: &'static str,
    #[serde(rename = "inputSchema")]
    input_schema: &'a serde_json::Value,
    annotations: Annotations,
}

/// What MCP lets a server say of a tool's effect, which clients use to tell reading from writing.
#[derive(Debug, Serialize)]
struct Annotations {
    #[serde(rename = "readOnlyHint")]
    read_only_hint: bool,
    #[serde(rename = "destructiveHint")]
    destructive_hint: bool,
    #[serde(rename = "openWorldHint")]
    open_world_hint: bool,
}

impl core::fmt::Debug for Prepared {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Prepared").finish_non_exhaustive()
    }
}
