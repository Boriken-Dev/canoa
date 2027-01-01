//! `speak` as sound that comes out while it is made: the first chunk of a long text is there before the last is.
//!
//! A backend that makes sound a chunk at a time (an `sdk_provider` whose `text_to_speech` says `stream`, a speech output provider
//! read as its utterance goes) offers an [`AudioFlow`]; one that makes the whole sound first is served whole and handed on as one
//! chunk, so a caller that asks for a stream is answered by every backend that can speak and starts playing at the first chunk
//! the backend has.

use alloc::sync::Arc;
use core::time::Duration;
use std::sync::PoisonError;
use std::time::Instant;

use batey_net::network::Network;
use canoa::sdk::{Audio, SpeakRequest};

use super::{Answer, Assist, Call, Done, Failure, Operation};

/// Sound being made: the chunks come in order, and the encoding, rate and channels of each are the same for the whole sound.
pub(crate) trait AudioFlow: Send {
    /// The next chunk, waiting until there is one; none once the sound is over.
    ///
    /// # Errors
    ///
    /// Why the backend could not finish; the chunks before it were answered first.
    fn next(&mut self) -> Result<Option<Audio>, String>;

    /// Ends the sound early and frees what makes it.
    fn stop(&mut self);
}

/// A sound that was made whole, handed on as one chunk.
struct Whole(Option<Audio>);

impl AudioFlow for Whole {
    fn next(&mut self) -> Result<Option<Audio>, String> {
        Ok(self.0.take())
    }

    fn stop(&mut self) {
        self.0 = None;
    }
}

impl Assist {
    /// Text to audio as it is made, from the first backend `choice` names that can open it: one that streams gives its chunks as it
    /// makes them, one that does not gives its whole sound as the one chunk. A backend that fails to open the sound is left alone for
    /// a while and the next is asked, as for every operation; a stream that fails after it started ends with the reason.
    ///
    /// # Errors
    ///
    /// Why no backend could start the sound.
    pub(crate) fn speak_stream(
        &self,
        network: &Arc<Network>,
        choice: &str,
        request: &SpeakRequest,
        timeout: Duration,
    ) -> Result<Done<Box<dyn AudioFlow>>, String> {
        let chain = self.chain(Operation::Speak, choice)?;
        let mut why = Vec::new();
        let mut waiting = Vec::new();
        for backend in chain {
            let id = backend.id().to_owned();
            if let Some((when, said)) = self
                .down
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&id)
                && when.elapsed() < self.retry
            {
                waiting.push(format!(
                    "{id} failed a moment ago ({said}) and is left alone for now"
                ));
                continue;
            }
            let opened = if backend.streams(Operation::Speak) {
                backend.speak_stream(network, request.clone(), timeout)
            } else {
                backend
                    .serve(network, Call::Speak(request.clone()), timeout)
                    .and_then(|answer| match answer {
                        Answer::Speak(reply) => {
                            Ok(Box::new(Whole(Some(reply.audio))) as Box<dyn AudioFlow>)
                        }
                        _ => Err(Failure::new("it answered another operation")),
                    })
            };
            match opened {
                Ok(flow) => {
                    self.down
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .remove(&id);
                    return Ok(Done {
                        value: flow,
                        backend: id,
                    });
                }
                Err(failure) => {
                    let said = if failure.signed_out {
                        format!("{id}: the account needs a new sign-in ({})", failure.why)
                    } else {
                        format!("{id}: {}", failure.why)
                    };
                    self.down
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(id, (Instant::now(), failure.why));
                    why.push(said);
                }
            }
        }
        why.extend(waiting);
        Err(why.join("; "))
    }
}
