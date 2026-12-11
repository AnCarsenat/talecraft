//! A scripted provider for tests: replays replies in order and records every request.

use std::sync::{Arc, Mutex};

use crate::chat::{ChatRequest, ChatResponse};

/// Replays scripted replies, then answers `(mock narrator)`. Clones share the script
/// and the record of requests.
#[derive(Debug, Clone, Default)]
pub struct MockProvider {
    replies: Arc<Mutex<Vec<ChatResponse>>>,
    requests: Arc<Mutex<Vec<ChatRequest>>>,
}

impl MockProvider {
    /// A mock that will answer with `replies`, in order.
    pub fn new(mut replies: Vec<ChatResponse>) -> Self {
        replies.reverse();
        MockProvider {
            replies: Arc::new(Mutex::new(replies)),
            requests: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Every request received so far.
    pub fn requests(&self) -> Vec<ChatRequest> {
        self.requests
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub(crate) fn chat(&self, request: &ChatRequest) -> ChatResponse {
        self.requests
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(request.clone());
        self.replies
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop()
            .unwrap_or_else(|| ChatResponse::text("(mock narrator)"))
    }
}
