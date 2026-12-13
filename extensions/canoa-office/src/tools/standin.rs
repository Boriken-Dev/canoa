//! A scripted object model for tests: objects whose members are fixed values or small functions, and a log of every call made on
//! them, so a test can say what a tool read and what it changed with no Office running.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use super::model::{Datum, Obj, Object};

/// Every call made on the objects built from one log, in order, as `get Name(args)`, `call Name(args)` and `set Name(args) = value`.
#[derive(Clone, Debug, Default)]
pub struct Log(Rc<RefCell<Vec<String>>>);

impl Log {
    /// A new, empty log.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The calls so far.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        self.0.borrow().clone()
    }

    /// Whether any call so far starts with `prefix`.
    #[must_use]
    pub fn has(&self, prefix: &str) -> bool {
        self.0.borrow().iter().any(|line| line.starts_with(prefix))
    }

    /// The calls that change something: every `call` and `set`.
    #[must_use]
    pub fn changes(&self) -> Vec<String> {
        self.0
            .borrow()
            .iter()
            .filter(|line| !line.starts_with("get "))
            .cloned()
            .collect()
    }

    fn push(&self, line: String) {
        self.0.borrow_mut().push(line);
    }
}

type Func = Box<dyn Fn(&[Datum]) -> Result<Datum, String>>;

enum Member {
    Constant(Datum),
    Function(Func),
    /// A property that takes arguments, as Excel's `Worksheet.Range`: read with `get`, and a `call` of it is refused as Office refuses it.
    Getter(Func),
}

/// A scripted object.
pub struct Standin {
    label: String,
    log: Log,
    members: RefCell<BTreeMap<String, Member>>,
}

impl Standin {
    /// An object called `label` (it names the object in the log) with no members.
    #[must_use]
    pub fn new(label: &str, log: &Log) -> Self {
        Self {
            label: label.to_owned(),
            log: log.clone(),
            members: RefCell::new(BTreeMap::new()),
        }
    }

    /// The member `name` holds `value`; a `set` replaces it.
    #[must_use]
    pub fn with(self, name: &str, value: impl Into<Datum>) -> Self {
        self.members
            .borrow_mut()
            .insert(name.to_owned(), Member::Constant(value.into()));
        self
    }

    /// The member `name` is an object.
    #[must_use]
    pub fn with_obj(self, name: &str, object: Obj) -> Self {
        self.with(name, Datum::Object(object))
    }

    /// The member `name` answers by calling `function` with the arguments.
    #[must_use]
    pub fn func(
        self,
        name: &str,
        function: impl Fn(&[Datum]) -> Result<Datum, String> + 'static,
    ) -> Self {
        self.members
            .borrow_mut()
            .insert(name.to_owned(), Member::Function(Box::new(function)));
        self
    }

    /// The member `name` is a property with arguments: only `get` reaches it.
    #[must_use]
    pub fn getter(
        self,
        name: &str,
        function: impl Fn(&[Datum]) -> Result<Datum, String> + 'static,
    ) -> Self {
        self.members
            .borrow_mut()
            .insert(name.to_owned(), Member::Getter(Box::new(function)));
        self
    }

    /// The object as a handle.
    #[must_use]
    pub fn obj(self) -> Obj {
        Obj::new(self)
    }

    /// A collection: `Count` and the 1-based `Item(index)` over `items`.
    #[must_use]
    pub fn collection(label: &str, log: &Log, items: Vec<Obj>) -> Self {
        let count = i64::try_from(items.len()).unwrap_or(i64::MAX);
        Self::new(label, log)
            .with("Count", count)
            .func("Item", move |args| {
                let index = args
                    .first()
                    .and_then(Datum::as_int)
                    .ok_or_else(|| "Item takes a number".to_owned())?;
                usize::try_from(index - 1)
                    .ok()
                    .and_then(|at| items.get(at))
                    .map(|item| Datum::Object(item.clone()))
                    .ok_or_else(|| format!("no item {index}"))
            })
    }

    fn show(args: &[Datum]) -> String {
        let parts: Vec<String> = args.iter().map(brief).collect();
        parts.join(", ")
    }

    fn read(&self, verb: &str, name: &str, args: &[Datum]) -> Result<Datum, String> {
        self.log.push(format!(
            "{verb} {}.{name}({})",
            self.label,
            Self::show(args)
        ));
        match self.members.borrow().get(name) {
            Some(Member::Constant(value)) => Ok(value.clone()),
            Some(Member::Function(function)) => function(args),
            Some(Member::Getter(function)) if verb == "get" => function(args),
            Some(Member::Getter(_)) => Err(format!("{} has no method {name}", self.label)),
            None => Err(format!("{} has no member {name}", self.label)),
        }
    }
}

/// A short form of a value for the log.
#[must_use]
pub fn brief(value: &Datum) -> String {
    match value {
        Datum::Null => "null".to_owned(),
        Datum::Bool(truth) => truth.to_string(),
        Datum::Int(number) => number.to_string(),
        Datum::Float(number) => number.to_string(),
        Datum::Date(date) => format!("date {date}"),
        Datum::Text(text) => format!("{text:?}"),
        Datum::Rows(rows) => format!(
            "{}x{}",
            rows.len(),
            rows.first().map_or(0, std::vec::Vec::len)
        ),
        Datum::Object(_) => "object".to_owned(),
    }
}

impl Object for Standin {
    fn get(&self, name: &str, args: &[Datum]) -> Result<Datum, String> {
        self.read("get", name, args)
    }

    fn call(&self, name: &str, args: &[Datum]) -> Result<Datum, String> {
        self.read("call", name, args)
    }

    fn set(&self, name: &str, args: &[Datum], value: Datum) -> Result<(), String> {
        self.log.push(format!(
            "set {}.{name}({}) = {}",
            self.label,
            Self::show(args),
            brief(&value)
        ));
        self.members
            .borrow_mut()
            .insert(name.to_owned(), Member::Constant(value));
        Ok(())
    }
}

impl core::fmt::Debug for Standin {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Standin")
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}
