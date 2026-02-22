use crate::core::resolver::ResolvedContent;
use crate::error::AppError;
use crossterm::event::{EventStream, KeyEvent, MouseEvent};
use futures::StreamExt;
use tokio::sync::mpsc;
use tokio::time::{interval, Duration};

pub enum TuiEvent {
    Key(KeyEvent),
    Mouse(MouseEvent),
    Resize(u16, u16),
    Tick,
    Status(String),
    Loaded(Result<ResolvedContent, AppError>),
}

/// Pump crossterm events and 100 ms ticks into a single channel.
pub async fn event_task(tx: mpsc::UnboundedSender<TuiEvent>) {
    let mut reader = EventStream::new();
    let mut tick = interval(Duration::from_millis(100));

    loop {
        tokio::select! {
            _ = tick.tick() => {
                if tx.send(TuiEvent::Tick).is_err() { break; }
            }
            maybe = reader.next() => {
                match maybe {
                    Some(Ok(crossterm::event::Event::Key(key))) => {
                        if tx.send(TuiEvent::Key(key)).is_err() { break; }
                    }
                    Some(Ok(crossterm::event::Event::Mouse(mouse))) => {
                        if tx.send(TuiEvent::Mouse(mouse)).is_err() { break; }
                    }
                    Some(Ok(crossterm::event::Event::Resize(w, h))) => {
                        if tx.send(TuiEvent::Resize(w, h)).is_err() { break; }
                    }
                    Some(Err(_)) | None => break,
                    _ => {}
                }
            }
        }
    }
}
