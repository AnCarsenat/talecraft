//! Server-sent events: how HTTP providers stream a reply.

/// The events of a streamed response.
pub(crate) struct Events {
    response: reqwest::Response,
    buffer: Vec<u8>,
    ended: bool,
}

/// Whether the server streams, rather than answering with one JSON document.
pub(crate) fn is_stream(response: &reqwest::Response) -> bool {
    let kind = response.headers().get(reqwest::header::CONTENT_TYPE);
    let kind = kind.and_then(|value| value.to_str().ok());
    kind.is_some_and(|kind| kind.starts_with("text/event-stream"))
}

impl Events {
    pub(crate) fn new(response: reqwest::Response) -> Self {
        Events {
            response,
            buffer: Vec::new(),
            ended: false,
        }
    }

    /// The data of the next event. `None` at the end.
    pub(crate) async fn next(&mut self) -> Result<Option<String>, reqwest::Error> {
        loop {
            // Both APIs write each event's data on one line. Lines are cut as bytes:
            // a chunk may end inside a character.
            while let Some(end) = self.buffer.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = self.buffer.drain(..=end).collect();
                if let Some(data) = data(&line) {
                    return Ok(Some(data));
                }
            }
            if self.ended {
                let line = std::mem::take(&mut self.buffer);
                return Ok(data(&line));
            }
            match self.response.chunk().await? {
                Some(chunk) => self.buffer.extend_from_slice(&chunk),
                None => self.ended = true,
            }
        }
    }
}

fn data(line: &[u8]) -> Option<String> {
    let line = String::from_utf8_lossy(line);
    let data = line.trim_end().strip_prefix("data:")?.trim_start();
    (!data.is_empty()).then(|| data.to_owned())
}
