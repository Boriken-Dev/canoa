//! The mark of what an agent started: a variable of its environment, which `canoa link` refuses at. What a marked program starts
//! is marked too, whichever of its parents have ended, so it holds where the line of parents the host reads does not. It is no
//! barrier to a program that takes it off on purpose.
//!
//! A host and its runners put it on what they start for agents and for themselves, and take it off what they start for the
//! person: a terminal's shell and an opener. [`crate::spawn::Agents`] puts it on only through the host's process starter: on
//! Windows, and on Unix with none, what only it starts, as the usage reader's program, is held by the parent check alone. On
//! Windows `coqui-acp-secrets` starts the command of `secret_use` itself, with an
//! environment of its own, so that one does not carry it.

/// The variable's name.
pub(crate) const NAME: &str = canoa::brand::AGENT_STARTED;

/// The value it is set to; that it is set is what counts.
pub(crate) const VALUE: &str = "1";

/// Whether this process carries it.
pub(crate) fn carried() -> bool {
    std::env::var_os(NAME).is_some()
}
