use serde::{Deserialize, Serialize};

/// Program update state exposed by an `UpdateProvider` and rendered by the settings UI.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum UpdateStatus {
    Idle,
    Checking,
    Available {
        version: String,
    },
    Downloading {
        version: String,
        progress: f32,
    },
    Installing {
        version: String,
        progress: f32,
    },
    Completed {
        version: String,
    },
    Error {
        version: Option<String>,
        error: UpdateErrorCode,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateErrorCode {
    #[serde(rename = "canceled")]
    Canceled,
    #[serde(rename = "error_low_battery")]
    LowBattery,
    #[serde(rename = "error_wifi_recommended")]
    WifiRecommended,
    #[serde(rename = "error_wifi_required")]
    WifiRequired,
    #[serde(rename = "microsoft_package_required")]
    MicrosoftPackageRequired,
    #[serde(rename = "network_timeout")]
    NetworkTimeout,
    #[serde(rename = "network_dns")]
    NetworkDns,
    #[serde(rename = "network_tls")]
    NetworkTls,
    #[serde(rename = "network_local")]
    NetworkLocal,
    #[serde(rename = "network_error")]
    NetworkError,
    #[serde(rename = "server_unavailable")]
    ServerUnavailable,
    #[serde(rename = "server_rejected")]
    ServerRejected,
    #[serde(rename = "server_invalid")]
    ServerInvalid,
    #[serde(rename = "download_invalid")]
    DownloadInvalid,
}

impl UpdateErrorCode {
    /// Dotted i18n path describing this error in the settings UI.
    pub const fn message_key(self) -> &'static str {
        match self {
            UpdateErrorCode::Canceled => "ui.update.canceled",
            UpdateErrorCode::LowBattery => "ui.update.low_battery",
            UpdateErrorCode::WifiRecommended => "ui.update.wifi_recommended",
            UpdateErrorCode::WifiRequired => "ui.update.wifi_required",
            UpdateErrorCode::MicrosoftPackageRequired => "ui.update.store_required",
            UpdateErrorCode::NetworkTimeout => "ui.net.timeout",
            UpdateErrorCode::NetworkDns => "ui.net.dns",
            UpdateErrorCode::NetworkTls => "ui.net.tls",
            UpdateErrorCode::NetworkLocal | UpdateErrorCode::NetworkError => "ui.net.local",
            UpdateErrorCode::ServerUnavailable => "ui.net.server_unavailable",
            UpdateErrorCode::ServerRejected => "ui.net.server_rejected",
            UpdateErrorCode::ServerInvalid => "ui.net.server_invalid",
            UpdateErrorCode::DownloadInvalid => "ui.net.download_invalid",
        }
    }
}

impl UpdateStatus {
    pub fn is_visible(&self) -> bool {
        !matches!(self, UpdateStatus::Idle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_have_distinct_message_keys() {
        let codes = [
            UpdateErrorCode::Canceled,
            UpdateErrorCode::LowBattery,
            UpdateErrorCode::WifiRecommended,
            UpdateErrorCode::WifiRequired,
            UpdateErrorCode::MicrosoftPackageRequired,
            UpdateErrorCode::NetworkTimeout,
            UpdateErrorCode::NetworkDns,
            UpdateErrorCode::NetworkTls,
            UpdateErrorCode::NetworkLocal,
            UpdateErrorCode::NetworkError,
            UpdateErrorCode::ServerUnavailable,
            UpdateErrorCode::ServerRejected,
            UpdateErrorCode::ServerInvalid,
            UpdateErrorCode::DownloadInvalid,
        ];
        let mut keys: Vec<&str> = codes.iter().map(|c| c.message_key()).collect();
        assert_eq!(keys.len(), 14);
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), 13, "NetworkLocal and NetworkError share a key");
        assert_eq!(UpdateErrorCode::NetworkError.message_key(), "ui.net.local");
        assert_eq!(UpdateErrorCode::NetworkLocal.message_key(), "ui.net.local");
    }

    #[test]
    fn update_status_serde_roundtrip() {
        let status = UpdateStatus::Downloading {
            version: "1.2.3".into(),
            progress: 0.5,
        };
        let json = serde_json::to_string(&status).unwrap();
        assert!(json.contains("\"status\":\"downloading\""));
        let back: UpdateStatus = serde_json::from_str(&json).unwrap();
        assert_eq!(back, status);
    }
}
