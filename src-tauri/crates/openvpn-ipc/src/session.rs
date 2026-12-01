use crate::client::send_command;
use crate::store::{append_history_event, upsert_recent_profile};
use crate::{Command, ResponsePayload, VpnStatus};

pub struct SessionStatus {
    pub status: VpnStatus,
    pub active_profile: Option<String>,
}

pub fn connect(profile_path: String) -> Result<String, String> {
    let response = send_command(Command::Connect {
        profile_path: profile_path.clone(),
    })?;
    match response {
        ResponsePayload::Ack { message } => {
            upsert_recent_profile(profile_path.clone())?;
            append_history_event(
                "connect_requested".to_string(),
                Some(profile_path),
                Some(message.clone()),
            )?;
            Ok(message)
        }
        ResponsePayload::Error { message } => {
            append_history_event(
                "connect_failed".to_string(),
                Some(profile_path),
                Some(message.clone()),
            )?;
            Err(message)
        }
        _ => Err("invalid daemon response".to_string()),
    }
}

pub fn disconnect() -> Result<String, String> {
    let response = send_command(Command::Disconnect)?;
    match response {
        ResponsePayload::Ack { ref message } => {
            append_history_event(
                "disconnect_requested".to_string(),
                None,
                Some(message.clone()),
            )?;
            Ok(message.clone())
        }
        ResponsePayload::Error { ref message } => Err(message.clone()),
        _ => Err("invalid daemon response".to_string()),
    }
}

pub fn status() -> Result<SessionStatus, String> {
    let response = send_command(Command::Status)?;
    match response {
        ResponsePayload::Status {
            status,
            active_profile,
        } => Ok(SessionStatus {
            status,
            active_profile,
        }),
        ResponsePayload::Error { message } => Err(message),
        _ => Err("invalid daemon response".to_string()),
    }
}
