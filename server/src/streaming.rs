//! Shared SSE response adapter for the backend and stateless Agent.
use crate::{models::inference::AnalysisEvent, AppResult};
use std::{future::Future, pin::Pin};
pub(crate) fn response_stream(
    future: Pin<
        Box<dyn Future<Output = AppResult<crate::models::analysis::AnalysisResult>> + Send>,
    >,
    mut receiver: tokio::sync::mpsc::Receiver<AnalysisEvent>,
) -> impl futures_core::Stream<Item = Result<axum::response::sse::Event, std::convert::Infallible>> + Send
{
    async_stream::stream! {
        let mut future = future;
        loop {
            let event = tokio::select! {
                biased;
                Some(event) = receiver.recv() => event,
                result = &mut future => {
                    while let Ok(queued) = receiver.try_recv() {
                        yield Ok(axum::response::sse::Event::default().json_data(queued).unwrap());
                    }
                    let event = match result {
                        Ok(result) => AnalysisEvent::Complete { result: Box::new(result) },
                        Err(error) => AnalysisEvent::Error { message: error.to_string() },
                    };
                    yield Ok(axum::response::sse::Event::default().json_data(event).unwrap());
                    break;
                }
            };
            yield Ok(axum::response::sse::Event::default().json_data(event).unwrap());
        }
    }
}
