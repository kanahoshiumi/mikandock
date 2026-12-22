use crate::client::discord_client;
use discord_ipc_rust::models::send::commands::{SelectVoiceChannelArgs, SentCommand};
use openaction::{Action, ActionUuid, Instance, OpenActionResult, async_trait};
use std::{sync::{Mutex, OnceLock}, time::{Duration, Instant}};
use tokio::sync::oneshot;

const INCOMING_TTL: Duration = Duration::from_secs(15);
type Pending = (Option<String>, oneshot::Sender<bool>);
fn incoming() -> &'static Mutex<Option<(String, Instant)>> {
    static VALUE: OnceLock<Mutex<Option<(String, Instant)>>> = OnceLock::new();
    VALUE.get_or_init(|| Mutex::new(None))
}
fn pending() -> &'static Mutex<Option<Pending>> {
    static VALUE: OnceLock<Mutex<Option<Pending>>> = OnceLock::new();
    VALUE.get_or_init(|| Mutex::new(None))
}
pub fn remember(channel: String) { *incoming().lock().unwrap() = Some((channel, Instant::now())); }
pub fn clear_incoming() { *incoming().lock().unwrap() = None; }
pub fn finished(channel: Option<String>) {
    let mut item = pending().lock().unwrap();
    if item.as_ref().is_some_and(|(target, _)| *target == channel) {
        if let Some((_, sender)) = item.take() { let _ = sender.send(true); }
    }
}
pub fn failed() { if let Some((_, sender)) = pending().lock().unwrap().take() { let _ = sender.send(false); } }

async fn execute(instance: &Instance, answer: bool) -> OpenActionResult<()> {
    let target = if answer {
        let value = incoming().lock().unwrap().take();
        match value {
            Some((id, at)) if at.elapsed() <= INCOMING_TTL => Some(id),
            _ => { instance.show_alert().await?; return Ok(()); }
        }
    } else { None };
    let (tx, rx) = oneshot::channel();
    let available = {
        let mut operation = pending().lock().unwrap();
        if operation.is_some() { false } else { *operation = Some((target.clone(), tx)); true }
    };
    if !available { instance.show_alert().await?; return Ok(()); }
    let sent = {
        let mut lock = discord_client().write().await;
        match lock.as_mut() {
            Some(client) => client.emit_command(&SentCommand::SelectVoiceChannel(SelectVoiceChannelArgs {
                channel_id: target, force: None, navigate: None, timeout: None,
            })).await.is_ok(),
            None => false,
        }
    };
    if !sent { failed(); }
    let ok = matches!(tokio::time::timeout(Duration::from_secs(4), rx).await, Ok(Ok(true)));
    if !ok { failed(); }
    if ok { instance.show_ok().await?; } else { instance.show_alert().await?; }
    Ok(())
}

pub struct AnswerCallAction;
#[derive(serde::Serialize, serde::Deserialize, Default)]
pub struct CallSettings {}
#[async_trait]
impl Action for AnswerCallAction {
    const UUID: ActionUuid = "me.amankhanna.oadiscord.answercall";
    type Settings = CallSettings;
    async fn key_up(&self, instance: &Instance, _: &CallSettings) -> OpenActionResult<()> { execute(instance, true).await }
}
pub struct DisconnectCallAction;
#[async_trait]
impl Action for DisconnectCallAction {
    const UUID: ActionUuid = "me.amankhanna.oadiscord.disconnectcall";
    type Settings = CallSettings;
    async fn key_up(&self, instance: &Instance, _: &CallSettings) -> OpenActionResult<()> { execute(instance, false).await }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pending_operation_accepts_only_the_expected_response() {
        let (tx, mut rx) = oneshot::channel();
        *pending().lock().unwrap() = Some((Some("target".into()), tx));
        finished(Some("other".into()));
        assert!(matches!(rx.try_recv(), Err(oneshot::error::TryRecvError::Empty)));
        finished(Some("target".into()));
        assert_eq!(rx.try_recv(), Ok(true));
        assert!(pending().lock().unwrap().is_none());
    }
}
