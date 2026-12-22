use crate::ipc_socket::DiscordIpcSocket;
use crate::models::receive::{ReceivedItem, events::ReturnedEvent};
use crate::models::send::commands::{AuthenticateArgs, SentCommand};
use crate::models::shared::User;
use crate::utils::create_packet_json;
use crate::{DiscordRPCError, Result};

use serde_json::json;
use tokio::task::JoinHandle;

#[allow(dead_code)]
enum OpCodes {
    Handshake,
    Frame,
    Close,
    Ping,
    Pong,
}

pub struct DiscordIpcClient {
    pub client_id: String,
    socket: DiscordIpcSocket,
    event_task: Option<JoinHandle<()>>,
}

impl DiscordIpcClient {
    /// Returns a newly constructed client and the active Discord user
    pub async fn create(client_id: String) -> Result<(DiscordIpcClient, User)> {
        let socket = DiscordIpcSocket::new().await?;
        let mut client = Self {
            client_id,
            socket,
            event_task: None,
        };

        client
            .socket
            .send(
                &json!({ "v": 1, "client_id": client.client_id }).to_string(),
                OpCodes::Handshake as u8,
            )
            .await?;
        let (_opcode, payload) = client.socket.recv().await?;
        let value: serde_json::Value = serde_json::from_str(&payload)?;
        if let Some(code) = value.get("code").and_then(|v| v.as_i64()) {
            return Err(DiscordRPCError::HandshakeRejected(code));
        }
        let payload = serde_json::from_value(value)?;

        match payload {
            ReturnedEvent::Ready(data) => Ok((client, data.user)),
            _ => Err(DiscordRPCError::CouldNotConnect),
        }
    }

    /// Authenticate with the RPC server using an OAuth2 access token
    /// This method will hang if called after setup_event_handler
    pub async fn authenticate(&mut self, access_token: String) -> Result<()> {
        let command = SentCommand::Authenticate(AuthenticateArgs { access_token });
        self.emit_command(&command).await?;
        self.socket.recv().await?;
        Ok(())
    }

    /// Send an arbitrary JSON string payload to the RPC server
    pub async fn emit_string(&mut self, payload: &str) -> Result<()> {
        self.socket.send(payload, OpCodes::Frame as u8).await
    }

    /// Send a command to the RPC server
    pub async fn emit_command(&mut self, command: &SentCommand) -> Result<()> {
        let mut command_json = command.to_json()?;
        let json_string = create_packet_json(&mut command_json)?;
        self.emit_string(&json_string).await
    }

    /// Set up an event handler that will be called whenever a value is received from the RPC server
    pub async fn setup_event_handler<F>(&mut self, func: F)
    where
        F: Fn(ReceivedItem) + Send + Sync + 'static,
    {
        if let Some(handle) = self.event_task.take() {
            handle.abort();
        }

        let mut socket_clone = self.socket.clone();
        self.event_task = Some(tokio::spawn(async move {
            loop {
                let Ok((_opcode, payload)) = socket_clone.recv().await else {
                    func(ReceivedItem::SocketClosed);
                    break;
                };
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&payload) {
                    let cmd = if v.get("cmd").and_then(|x| x.as_str()) == Some("AUTHORIZE") { "authorize" } else { "other" };
                    let evt = if v.get("evt").and_then(|x| x.as_str()) == Some("ERROR") { "error" } else { "other" };
                    eprintln!("DIAG_FRAME={cmd}_{evt}");
                }
                match serde_json::from_str::<ReceivedItem>(&payload) {
                    Ok(item) => {
                        if let ReceivedItem::Event(event) = &item {
                            if let ReturnedEvent::Error(data) = &**event {
                                let message = data.message.to_lowercase();
                                let kind = ["invalid_scope", "access_denied", "invalid_client", "unauthorized_client", "invalid_request", "temporarily_unavailable", "redirect_uri_mismatch"]
                                    .into_iter().find(|value| message.contains(value)).unwrap_or("other");
                                let detail = if message.contains("redirect") { "redirect" } else if message.contains("scope") { "scope" } else if message.contains("client") { "client" } else if message.contains("permission") { "permission" } else if message.contains("missing") || message.contains("required") { "missing" } else { "other" };
                                eprintln!("DIAG_RPC_ERROR={}:{}:{}", data.code, kind, detail);
                            }
                        }
                        func(item)
                    },
                    Err(error) => eprintln!("DIAG_RPC_JSON_ERROR={:?}", error.classify()),
                }
            }
        }));
    }

    /// Remove the event handler
    pub fn remove_event_handler(&mut self) {
        if let Some(handle) = self.event_task.take() {
            handle.abort();
        }
    }
}

impl Drop for DiscordIpcClient {
    fn drop(&mut self) {
        self.remove_event_handler();
    }
}
