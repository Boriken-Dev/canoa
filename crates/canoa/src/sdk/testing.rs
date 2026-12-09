//! A stand-in for the host's lent HTTP: canned answers by method and path, and a record of what was asked, so a provider is tested
//! against recorded answers and no network.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use std::sync::{Mutex, PoisonError};

use coqui_acp_api::guatiao::library::{Object, ProviderError};

use super::{BodyChunk, BodyHead, HttpReply, HttpRequest, LentBody, LentHttp};

/// One canned answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    /// `GET` or `POST`.
    pub method: String,
    /// The path the request names.
    pub path: String,
    /// The status answered.
    pub status: u16,
    /// The body answered.
    pub body: Vec<u8>,
}

impl Route {
    /// A `method` request of `path` answered `status` with `body`.
    #[must_use]
    pub fn new(method: &str, path: &str, status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            method: method.to_owned(),
            path: path.to_owned(),
            status,
            body: body.into(),
        }
    }
}

/// What a [`Recorded`] was asked, kept after the stand-in is handed over.
#[derive(Debug, Clone, Default)]
pub struct Asked(Arc<Mutex<Vec<HttpRequest>>>);

impl Asked {
    /// The requests so far, oldest first.
    #[must_use]
    pub fn requests(&self) -> Vec<HttpRequest> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// A [`LentHttp`] that answers from its routes, and `404` to any other request.
#[derive(Debug, Clone)]
pub struct Recorded {
    routes: Vec<Route>,
    asked: Asked,
    piece: usize,
}

impl Recorded {
    /// A stand-in answering `routes`, and what it will be asked.
    #[must_use]
    pub fn new(routes: Vec<Route>) -> (Self, Asked) {
        let asked = Asked::default();
        (
            Self {
                routes,
                asked: asked.clone(),
                piece: usize::MAX,
            },
            asked,
        )
    }

    /// The same stand-in, which hands a streamed body out `bytes` at a time (the whole body as one chunk by default).
    #[must_use]
    pub fn pieces(mut self, bytes: usize) -> Self {
        self.piece = bytes.max(1);
        self
    }

    fn answer(&self, request: HttpRequest) -> HttpReply {
        let found = self
            .routes
            .iter()
            .find(|route| route.method == request.method && route.path == request.path)
            .map(|route| HttpReply::new(route.status, route.body.clone()));
        self.asked
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request);
        found.unwrap_or_else(|| HttpReply::new(404, "{\"error\":\"no such route\"}"))
    }
}

impl LentHttp for Recorded {
    fn request(&self, request: HttpRequest) -> Result<HttpReply, ProviderError> {
        Ok(self.answer(request))
    }

    fn stream(&self, request: HttpRequest) -> Result<Object<dyn LentBody>, ProviderError> {
        let reply = self.answer(request);
        let mut rest = reply.body.0;
        let mut chunks = Vec::new();
        while !rest.is_empty() {
            let tail = rest.split_off(self.piece.min(rest.len()));
            chunks.push(core::mem::replace(&mut rest, tail));
        }
        chunks.reverse();
        Ok(Pieces {
            head: BodyHead::new(reply.status),
            rest: Mutex::new(chunks),
        }
        .into_object())
    }
}

/// A body handed out piece by piece.
struct Pieces {
    head: BodyHead,
    rest: Mutex<Vec<Vec<u8>>>,
}

impl LentBody for Pieces {
    fn head(&self) -> Result<BodyHead, ProviderError> {
        Ok(self.head.clone())
    }

    fn next(&self) -> Result<BodyChunk, ProviderError> {
        Ok(self
            .rest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop()
            .map_or_else(BodyChunk::end, BodyChunk::of))
    }

    fn stop(&self) -> Result<(), ProviderError> {
        self.rest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        Ok(())
    }
}
