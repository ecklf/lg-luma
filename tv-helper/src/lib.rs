//! Privileged, bounded TV operations. Shared with Luma for its already-root Home process.
//! Only a configured button mapper runs a persistent helper child.
pub mod capture;
pub mod files;
pub mod home;
pub mod input;
pub mod shortcut;
#[cfg(unix)]
pub mod shortcut_setting;
pub mod system;
pub mod uninstall;

pub type Result<T> = std::result::Result<T, String>;
pub const APP: &str = "com.ecklf.luma";
pub const BREEZYFIN_APP_ID: &str = "com.breezyfin.app";
pub const ROOTS: [&str; 5] = [
    "/media/developer/apps/usr/palm/applications",
    "/media/cryptofs/apps/usr/palm/applications",
    "/usr/palm/applications",
    "/media/system/apps/usr/palm/applications",
    "/mnt/otncabi/usr/palm/applications",
];
pub fn valid_app_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .split(['.', '_', '-'])
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
}
pub fn accepted(reply: serde_json::Value) -> Result<serde_json::Value> {
    if reply
        .get("returnValue")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        Ok(reply)
    } else {
        Err(format!("TV service refused: {reply}"))
    }
}

#[cfg(test)]
mod tests;
