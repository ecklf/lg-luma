use super::{
    ErrorKind, JellyfinError, Result,
    credentials::{
        MAX_ID_LENGTH, MAX_QC_SECRET_LENGTH, MAX_TOKEN_LENGTH, SecretBytes, SecretString,
        wipe_string,
    },
    err,
    library::ArtworkKind,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{fmt, io::Read, net::Ipv4Addr, path::Path, time::Duration};

const MAX_URL_LENGTH: usize = 2048;
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
const MAX_ARTWORK_BYTES: usize = 8 * 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const METADATA_TIMEOUT: Duration = Duration::from_secs(8);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const LOGOUT_TIMEOUT: Duration = Duration::from_secs(5);
const CLIENT_NAME: &str = "Luma";
const DEVICE_NAME: &str = "Luma";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Stable non-secret client identifier derived from the installation's
/// preferences path. FNV-1a is used only for identity, never as a secret.
pub fn device_id_for(preferences: &Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in preferences.as_os_str().as_encoded_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NormalizedServerUrl {
    /// Normalized origin plus optional reverse-proxy subpath, without a
    /// trailing slash.
    pub url: String,
    pub scheme: String,
    pub host: String,
    pub port: Option<u16>,
    /// Empty or a leading-slash subpath.
    pub base_path: String,
    pub used_http_default: bool,
    pub needs_http_consent: bool,
}

impl NormalizedServerUrl {
    fn authority(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        match self.port {
            Some(port) => format!("{host}:{port}"),
            None => host,
        }
    }
}

fn invalid_url() -> JellyfinError {
    err(ErrorKind::InvalidUrl)
}

fn valid_host(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 || !host.is_ascii() {
        return false;
    }
    if host.starts_with('.') || host.ends_with('.') {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.iter().any(|label| {
        label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    }) {
        return false;
    }
    // A host made only of digits and dots must be a valid IPv4 literal.
    if host
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.')
        && host.parse::<Ipv4Addr>().is_err()
    {
        return false;
    }
    true
}

fn valid_path(path: &str) -> bool {
    if !path.starts_with('/') {
        return false;
    }
    let bytes = path.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'%' {
            if index + 2 >= bytes.len()
                || !bytes[index + 1].is_ascii_hexdigit()
                || !bytes[index + 2].is_ascii_hexdigit()
            {
                return false;
            }
            index += 3;
            continue;
        }
        let allowed = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'.'
                    | b'_'
                    | b'~'
                    | b'/'
                    | b'!'
                    | b'$'
                    | b'&'
                    | b'\''
                    | b'('
                    | b')'
                    | b'*'
                    | b'+'
                    | b','
                    | b';'
                    | b'='
                    | b':'
                    | b'@'
            );
        if !allowed {
            return false;
        }
        index += 1;
    }
    true
}

fn normalized_base_path(path: &str) -> Result<String> {
    if path.is_empty() || path == "/" {
        return Ok(String::new());
    }
    if !valid_path(path) {
        return Err(invalid_url());
    }
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    for segment in trimmed.split('/').skip(1) {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(invalid_url());
        }
    }
    Ok(trimmed.to_string())
}

/// Validate and normalize a user-entered Jellyfin server URL. Bare hosts
/// default to plain HTTP and report that explicit consent is required.
pub fn normalize_server_url(input: &str) -> Result<NormalizedServerUrl> {
    let input = input.trim();
    if input.is_empty()
        || input.len() > MAX_URL_LENGTH
        || input
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
        || input.contains('?')
        || input.contains('#')
    {
        return Err(invalid_url());
    }

    let (scheme, rest, used_http_default) = if let Some((scheme, rest)) = input.split_once("://") {
        let scheme = scheme.to_ascii_lowercase();
        if scheme != "http" && scheme != "https" {
            return Err(invalid_url());
        }
        (scheme, rest, false)
    } else {
        ("http".to_string(), input, true)
    };

    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, ""),
    };
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains('[') && !authority.starts_with('[')
    {
        return Err(invalid_url());
    }

    let (host, port) = if let Some(after_open) = authority.strip_prefix('[') {
        let Some((host, after_close)) = after_open.split_once(']') else {
            return Err(invalid_url());
        };
        let ipv6: std::net::Ipv6Addr = host.parse().map_err(|_| invalid_url())?;
        if after_close.is_empty() {
            (ipv6.to_string(), None)
        } else {
            let Some(port) = after_close.strip_prefix(':') else {
                return Err(invalid_url());
            };
            (ipv6.to_string(), Some(parse_port(port)?))
        }
    } else {
        let colon_count = authority.bytes().filter(|byte| *byte == b':').count();
        if colon_count > 1 {
            return Err(invalid_url());
        }
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(parse_port(port)?)),
            None => (authority, None),
        };
        let host = host.to_ascii_lowercase();
        if !valid_host(&host) {
            return Err(invalid_url());
        }
        (host, port)
    };

    let base_path = normalized_base_path(path)?;
    let port = match port {
        Some(port) => Some(port),
        // Jellyfin's default HTTP port is 8096 when no scheme/port was typed.
        None if used_http_default => Some(8096),
        None => None,
    };
    let authority = {
        let host = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.clone()
        };
        match port {
            Some(port) => format!("{host}:{port}"),
            None => host,
        }
    };
    let url = format!("{scheme}://{authority}{base_path}");
    if url.len() > MAX_URL_LENGTH {
        return Err(invalid_url());
    }
    Ok(NormalizedServerUrl {
        url,
        needs_http_consent: scheme == "http",
        scheme,
        host,
        port,
        base_path,
        used_http_default,
    })
}

fn parse_port(port: &str) -> Result<u16> {
    if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid_url());
    }
    let port: u16 = port.parse().map_err(|_| invalid_url())?;
    if port == 0 {
        return Err(invalid_url());
    }
    Ok(port)
}

fn validate_test_origin(server: &str) -> Result<String> {
    if cfg!(all(feature = "webos", target_arch = "arm")) {
        return Err(invalid_url());
    }
    let uri: ureq::http::Uri = server.parse().map_err(|_| invalid_url())?;
    if uri.scheme_str() != Some("http")
        || uri.query().is_some()
        || uri.path() != "/"
        || uri.authority().is_none()
    {
        return Err(invalid_url());
    }
    let authority = uri.authority().unwrap().as_str();
    if authority.contains('@') {
        return Err(invalid_url());
    }
    let (host, port) = if let Some(after_open) = authority.strip_prefix('[') {
        let Some((host, after_close)) = after_open.split_once(']') else {
            return Err(invalid_url());
        };
        let Some(port) = after_close.strip_prefix(':') else {
            return Err(invalid_url());
        };
        (host, parse_port(port)?)
    } else {
        let (host, port) = authority.split_once(':').ok_or_else(invalid_url)?;
        (host, parse_port(port)?)
    };
    let host = host.to_ascii_lowercase();
    if !matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1") {
        return Err(invalid_url());
    }
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host
    };
    Ok(format!("http://{host}:{port}"))
}

fn escape_header_value(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '"' | '\\' => {
                escaped.push('\\');
                escaped.push(c);
            }
            c if c.is_control() => {}
            c => escaped.push(c),
        }
    }
    escaped
}

fn authorization_header(device_id: &str, token: Option<&str>) -> String {
    let mut header = format!(
        "MediaBrowser Client=\"{}\", Device=\"{}\", DeviceId=\"{}\", Version=\"{}\"",
        escape_header_value(CLIENT_NAME),
        escape_header_value(DEVICE_NAME),
        escape_header_value(device_id),
        escape_header_value(APP_VERSION),
    );
    if let Some(token) = token {
        header.push_str(", Token=\"");
        header.push_str(&escape_header_value(token));
        header.push('"');
    }
    header
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerInfo {
    pub server_url: String,
    pub server_id: String,
    pub server_name: String,
    pub version: String,
    pub product_name: String,
    pub used_http_default: bool,
    pub needs_http_consent: bool,
}

#[derive(Clone)]
pub struct Client {
    metadata: ureq::Agent,
    request: ureq::Agent,
    logout_agent: ureq::Agent,
    device_id: String,
    test_origin: Option<String>,
}

fn agent(global: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(global))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .max_redirects(0)
        .http_status_as_error(false)
        .proxy(None)
        .user_agent("LumaNative")
        .build()
        .new_agent()
}

impl Client {
    pub fn new(preferences: &Path, test_server: Option<&str>) -> Result<Self> {
        let test_origin = test_server.map(validate_test_origin).transpose()?;
        Ok(Self {
            metadata: agent(METADATA_TIMEOUT),
            request: agent(REQUEST_TIMEOUT),
            logout_agent: agent(LOGOUT_TIMEOUT),
            device_id: device_id_for(preferences),
            test_origin,
        })
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub(crate) fn test_origin(&self) -> Option<&str> {
        self.test_origin.as_deref()
    }

    fn endpoint_url(&self, server: &NormalizedServerUrl, endpoint: &str) -> String {
        match &self.test_origin {
            Some(origin) => format!("{origin}{}{endpoint}", server.base_path),
            None => format!("{}{endpoint}", server.url),
        }
    }

    fn ensure_http_allowed(server: &NormalizedServerUrl, allow_http: bool) -> Result<()> {
        if server.needs_http_consent && !allow_http {
            Err(err(ErrorKind::HttpNotAllowed))
        } else {
            Ok(())
        }
    }

    fn identity_header(&self, token: Option<&str>) -> String {
        authorization_header(&self.device_id, token)
    }

    fn parse_response(
        &self,
        result: std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<(u16, Option<String>, SecretBytes)> {
        self.parse_response_limit(result, MAX_BODY_BYTES)
    }

    fn parse_response_limit(
        &self,
        result: std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
        max_bytes: usize,
    ) -> Result<(u16, Option<String>, SecretBytes)> {
        let mut response = result.map_err(classify_ureq_error)?;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let mut bytes = SecretBytes::new(Vec::new());
        let mut reader = response.body_mut().as_reader().take(max_bytes as u64 + 1);
        bytes.read_from(&mut reader).map_err(classify_io_error)?;
        if bytes.len() > max_bytes {
            return Err(err(ErrorKind::ResponseTooLarge));
        }
        Ok((status, content_type, bytes))
    }

    fn require_json(
        status: u16,
        content_type: Option<&str>,
        body: &[u8],
    ) -> Result<serde_json::Value> {
        if !(200..=299).contains(&status) {
            return Err(status_error(status));
        }
        if !content_type.is_some_and(is_json_content_type) {
            return Err(err(ErrorKind::InvalidResponse));
        }
        serde_json::from_slice(body).map_err(|_| err(ErrorKind::InvalidResponse))
    }

    fn require_json_type<T: DeserializeOwned>(
        status: u16,
        content_type: Option<&str>,
        body: &[u8],
    ) -> Result<T> {
        if !(200..=299).contains(&status) {
            return Err(status_error(status));
        }
        if !content_type.is_some_and(is_json_content_type) {
            return Err(err(ErrorKind::InvalidResponse));
        }
        serde_json::from_slice(body).map_err(|_| err(ErrorKind::InvalidResponse))
    }

    /// `GET /System/Info/Public` is unauthenticated server metadata only: no
    /// credentials, password or session token are sent. The explicit plain-HTTP
    /// consent requirement applies to authenticated Quick Connect/password
    /// requests and is enforced by `ensure_http_allowed` there.
    pub fn validate_server(&self, server: &NormalizedServerUrl) -> Result<ServerInfo> {
        self.validate_server_with_agent(server, &self.metadata)
    }

    /// Short, cancellable discovery probe; never waits the full metadata timeout
    /// per candidate. Callers enforce the overall discovery deadline.
    pub(crate) fn validate_server_with_timeout(
        &self,
        server: &NormalizedServerUrl,
        timeout: Duration,
    ) -> Result<ServerInfo> {
        let timeout = timeout.min(CONNECT_TIMEOUT);
        if timeout.is_zero() {
            return Err(err(ErrorKind::Timeout));
        }
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .timeout_connect(Some(timeout))
            .max_redirects(0)
            .http_status_as_error(false)
            .proxy(None)
            .user_agent("LumaNative")
            .build()
            .new_agent();
        self.validate_server_with_agent(server, &agent)
    }

    fn validate_server_with_agent(
        &self,
        server: &NormalizedServerUrl,
        metadata: &ureq::Agent,
    ) -> Result<ServerInfo> {
        let url = self.endpoint_url(server, "/System/Info/Public");
        let response = metadata
            .get(&url)
            .header("Accept", "application/json")
            .call();
        let (status, content_type, body) = self.parse_response(response)?;
        if status == 503 || status == 429 || status >= 500 {
            return Err(err(ErrorKind::ServerError));
        }
        if status == 401 {
            return Err(err(ErrorKind::Unauthorized));
        }
        if status == 403 {
            return Err(err(ErrorKind::Forbidden));
        }
        if (300..=399).contains(&status) {
            return Err(err(ErrorKind::Redirect));
        }
        if status != 200 {
            return Err(err(ErrorKind::NotJellyfin));
        }
        if !content_type.as_deref().is_some_and(is_json_content_type) {
            return Err(err(ErrorKind::NotJellyfin));
        }
        let value: PublicInfoDto =
            serde_json::from_slice(body.expose()).map_err(|_| err(ErrorKind::NotJellyfin))?;
        let Some(product_name) = value.product_name else {
            return Err(err(ErrorKind::NotJellyfin));
        };
        if !product_name.to_ascii_lowercase().contains("jellyfin") {
            return Err(err(ErrorKind::NotJellyfin));
        }
        let Some(server_id) = value
            .id
            .as_deref()
            .and_then(|id| valid_id(id, MAX_ID_LENGTH))
        else {
            return Err(err(ErrorKind::NotJellyfin));
        };
        let server_name = value
            .server_name
            .map(|name| clean_label(&name))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Jellyfin".to_string());
        Ok(ServerInfo {
            server_url: server.url.clone(),
            server_id,
            server_name,
            version: value.version.map(|v| clean_label(&v)).unwrap_or_default(),
            product_name: clean_label(&product_name),
            used_http_default: server.used_http_default,
            needs_http_consent: server.needs_http_consent,
        })
    }

    pub(crate) fn quick_connect_enabled(
        &self,
        server: &NormalizedServerUrl,
        allow_http: bool,
    ) -> Result<bool> {
        Self::ensure_http_allowed(server, allow_http)?;
        let url = self.endpoint_url(server, "/QuickConnect/Enabled");
        let response = self
            .request
            .get(&url)
            .header("Accept", "application/json")
            .header("Authorization", &self.identity_header(None))
            .call();
        let (status, content_type, body) = self.parse_response(response)?;
        match status {
            200 => {
                let value = Self::require_json(status, content_type.as_deref(), body.expose())?;
                value
                    .as_bool()
                    .ok_or_else(|| err(ErrorKind::InvalidResponse))
            }
            401 | 403 | 404 => Err(err(ErrorKind::QuickConnectDisabled)),
            503 | 500..=599 | 429 => Err(err(ErrorKind::ServerError)),
            _ if (300..=399).contains(&status) => Err(err(ErrorKind::Redirect)),
            _ => Err(status_error(status)),
        }
        .and_then(|enabled| {
            if enabled {
                Ok(true)
            } else {
                Err(err(ErrorKind::QuickConnectDisabled))
            }
        })
    }

    pub(crate) fn initiate_quick_connect(
        &self,
        server: &NormalizedServerUrl,
        allow_http: bool,
    ) -> Result<QuickConnectData> {
        Self::ensure_http_allowed(server, allow_http)?;
        let url = self.endpoint_url(server, "/QuickConnect/Initiate");
        let response = self
            .request
            .post(&url)
            .header("Accept", "application/json")
            .header("Authorization", &self.identity_header(None))
            .send_empty();
        let (status, content_type, body) = self.parse_response(response)?;
        match status {
            200 => {
                let data: QuickConnectDto =
                    Self::require_json_type(status, content_type.as_deref(), body.expose())?;
                parse_quick_connect_data(data)
            }
            400 => Err(err(ErrorKind::InvalidResponse)),
            // Jellyfin reports Quick Connect disabled as 401 on Initiate as well.
            401 | 404 => Err(err(ErrorKind::QuickConnectDisabled)),
            403 => Err(err(ErrorKind::Forbidden)),
            503 | 500..=599 | 429 => Err(err(ErrorKind::ServerError)),
            _ if (300..=399).contains(&status) => Err(err(ErrorKind::Redirect)),
            _ => Err(status_error(status)),
        }
    }

    pub(crate) fn poll_quick_connect(
        &self,
        server: &NormalizedServerUrl,
        allow_http: bool,
        secret: &str,
    ) -> Result<QuickConnectData> {
        Self::ensure_http_allowed(server, allow_http)?;
        let url = self.endpoint_url(server, "/QuickConnect/Connect");
        let response = self
            .request
            .get(&url)
            .query("secret", secret)
            .header("Accept", "application/json")
            .header("Authorization", &self.identity_header(None))
            .call();
        let (status, content_type, body) = self.parse_response(response)?;
        match status {
            200 => {
                let data: QuickConnectDto =
                    Self::require_json_type(status, content_type.as_deref(), body.expose())?;
                parse_quick_connect_data(data)
            }
            404 => Err(err(ErrorKind::QuickConnectExpired)),
            401 | 403 => Err(err(ErrorKind::QuickConnectDisabled)),
            400 => Err(err(ErrorKind::InvalidResponse)),
            503 | 500..=599 | 429 => Err(err(ErrorKind::ServerError)),
            _ if (300..=399).contains(&status) => Err(err(ErrorKind::Redirect)),
            _ => Err(status_error(status)),
        }
    }

    pub(crate) fn authenticate_quick_connect(
        &self,
        server: &NormalizedServerUrl,
        allow_http: bool,
        secret: &str,
    ) -> Result<AuthResult> {
        Self::ensure_http_allowed(server, allow_http)?;
        let url = self.endpoint_url(server, "/Users/AuthenticateWithQuickConnect");
        let mut body = serde_json::to_vec(&QuickConnectBody { secret })
            .map_err(|_| err(ErrorKind::InvalidResponse))?;
        let response = self
            .request
            .post(&url)
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .send(body.as_slice());
        zero_bytes(&mut body);
        let (status, content_type, bytes) = self.parse_response(response)?;
        match status {
            200 => {
                let dto: AuthResultDto =
                    Self::require_json_type(status, content_type.as_deref(), bytes.expose())?;
                parse_auth_result(dto)
            }
            400 => Err(err(ErrorKind::InvalidResponse)),
            401 => Err(err(ErrorKind::Unauthorized)),
            403 => Err(err(ErrorKind::Forbidden)),
            503 | 500..=599 | 429 => Err(err(ErrorKind::ServerError)),
            _ if (300..=399).contains(&status) => Err(err(ErrorKind::Redirect)),
            _ => Err(status_error(status)),
        }
    }

    pub(crate) fn authenticate_by_name(
        &self,
        server: &NormalizedServerUrl,
        allow_http: bool,
        username: &str,
        password: &str,
    ) -> Result<AuthResult> {
        Self::ensure_http_allowed(server, allow_http)?;
        let url = self.endpoint_url(server, "/Users/AuthenticateByName");
        let mut body = serde_json::to_vec(&PasswordBody { username, password })
            .map_err(|_| err(ErrorKind::InvalidResponse))?;
        let response = self
            .request
            .post(&url)
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .header("Authorization", &self.identity_header(None))
            .send(body.as_slice());
        zero_bytes(&mut body);
        let (status, content_type, bytes) = self.parse_response(response)?;
        match status {
            200 => {
                let dto: AuthResultDto =
                    Self::require_json_type(status, content_type.as_deref(), bytes.expose())?;
                parse_auth_result(dto)
            }
            400 => Err(err(ErrorKind::InvalidResponse)),
            401 => Err(err(ErrorKind::Unauthorized)),
            403 => Err(err(ErrorKind::Forbidden)),
            503 | 500..=599 | 429 => Err(err(ErrorKind::ServerError)),
            _ if (300..=399).contains(&status) => Err(err(ErrorKind::Redirect)),
            _ => Err(status_error(status)),
        }
    }

    pub(crate) fn probe_session(
        &self,
        server: &NormalizedServerUrl,
        allow_http: bool,
        token: &str,
    ) -> Result<UserProbe> {
        Self::ensure_http_allowed(server, allow_http)?;
        let url = self.endpoint_url(server, "/Users/Me");
        let mut authorization = self.identity_header(Some(token));
        let response = self
            .request
            .get(&url)
            .header("Accept", "application/json")
            .header("Authorization", &authorization)
            .call();
        wipe_string(&mut authorization);
        let (status, content_type, body) = self.parse_response(response)?;
        match status {
            200 => {
                let dto: UserDto =
                    Self::require_json_type(status, content_type.as_deref(), body.expose())?;
                let id = valid_id(&dto.id, MAX_ID_LENGTH)
                    .ok_or_else(|| err(ErrorKind::InvalidResponse))?;
                Ok(UserProbe {
                    id,
                    name: clean_label(&dto.name),
                    server_id: dto
                        .server_id
                        .and_then(|value| valid_id(&value, MAX_ID_LENGTH)),
                })
            }
            401 => Err(err(ErrorKind::Unauthorized)),
            403 => Err(err(ErrorKind::Forbidden)),
            503 | 500..=599 | 429 => Err(err(ErrorKind::ServerError)),
            _ if (300..=399).contains(&status) => Err(err(ErrorKind::Redirect)),
            _ => Err(status_error(status)),
        }
    }

    pub(crate) fn fetch_authenticated_json(
        &self,
        server: &NormalizedServerUrl,
        allow_http: bool,
        token: &str,
        path_and_query: &str,
    ) -> Result<serde_json::Value> {
        Self::ensure_http_allowed(server, allow_http)?;
        if !path_and_query.starts_with('/')
            || path_and_query.len() > 4096
            || path_and_query.chars().any(char::is_control)
        {
            return Err(err(ErrorKind::InvalidUrl));
        }
        let url = self.endpoint_url(server, path_and_query);
        let mut authorization = self.identity_header(Some(token));
        let response = self
            .request
            .get(&url)
            .header("Accept", "application/json")
            .header("Authorization", &authorization)
            .call();
        wipe_string(&mut authorization);
        let (status, content_type, body) = self.parse_response(response)?;
        match status {
            200..=299 => Self::require_json(status, content_type.as_deref(), body.expose()),
            401 => Err(err(ErrorKind::Unauthorized)),
            403 => Err(err(ErrorKind::Forbidden)),
            503 | 500..=599 | 429 => Err(err(ErrorKind::ServerError)),
            _ if (300..=399).contains(&status) => Err(err(ErrorKind::Redirect)),
            _ => Err(status_error(status)),
        }
    }

    pub(crate) fn fetch_artwork_image(
        &self,
        server: &NormalizedServerUrl,
        allow_http: bool,
        token: &str,
        item_id: &str,
        kind: ArtworkKind,
    ) -> Result<ArtworkBytes> {
        Self::ensure_http_allowed(server, allow_http)?;
        let path = match kind {
            ArtworkKind::Primary => format!(
                "/Items/{}/Images/Primary?maxWidth=640&quality=80",
                encode_component(item_id)
            ),
            ArtworkKind::Backdrop => format!(
                "/Items/{}/Images/Backdrop/0?maxWidth=1920&quality=80",
                encode_component(item_id)
            ),
            ArtworkKind::Thumb => format!(
                "/Items/{}/Images/Thumb/0?maxWidth=640&quality=80",
                encode_component(item_id)
            ),
        };
        let url = self.endpoint_url(server, &path);
        let mut authorization = self.identity_header(Some(token));
        let response = self
            .request
            .get(&url)
            .header("Accept", "image/jpeg, image/png, image/webp")
            .header("Authorization", &authorization)
            .call();
        wipe_string(&mut authorization);
        let (status, content_type, body) =
            self.parse_response_limit(response, MAX_ARTWORK_BYTES)?;
        match status {
            200..=299 => {
                let content_type = content_type.ok_or_else(|| err(ErrorKind::InvalidResponse))?;
                let kind = content_type
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                if !matches!(
                    kind.as_str(),
                    "image/jpeg" | "image/jpg" | "image/png" | "image/webp"
                ) {
                    return Err(err(ErrorKind::InvalidResponse));
                }
                Ok(ArtworkBytes {
                    bytes: body.expose().to_vec(),
                    content_type: kind,
                })
            }
            401 => Err(err(ErrorKind::Unauthorized)),
            403 => Err(err(ErrorKind::Forbidden)),
            503 | 500..=599 | 429 => Err(err(ErrorKind::ServerError)),
            _ if (300..=399).contains(&status) => Err(err(ErrorKind::Redirect)),
            _ => Err(status_error(status)),
        }
    }

    pub(crate) fn logout(
        &self,
        server: &NormalizedServerUrl,
        allow_http: bool,
        token: &str,
    ) -> Result<()> {
        Self::ensure_http_allowed(server, allow_http)?;
        let url = self.endpoint_url(server, "/Sessions/Logout");
        let mut authorization = self.identity_header(Some(token));
        let response = self
            .logout_agent
            .post(&url)
            .header("Accept", "application/json")
            .header("Authorization", &authorization)
            .send_empty();
        wipe_string(&mut authorization);
        let (status, _, _) = self.parse_response(response)?;
        match status {
            204 => Ok(()),
            200..=299 => Ok(()),
            401 => Err(err(ErrorKind::Unauthorized)),
            403 => Err(err(ErrorKind::Forbidden)),
            503 | 500..=599 | 429 => Err(err(ErrorKind::ServerError)),
            _ if (300..=399).contains(&status) => Err(err(ErrorKind::Redirect)),
            _ => Err(status_error(status)),
        }
    }
}

fn zero_bytes(bytes: &mut [u8]) {
    for byte in bytes {
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

#[derive(Serialize)]
struct QuickConnectBody<'a> {
    #[serde(rename = "Secret")]
    secret: &'a str,
}

#[derive(Serialize)]
struct PasswordBody<'a> {
    #[serde(rename = "Username")]
    username: &'a str,
    #[serde(rename = "Pw")]
    password: &'a str,
}

fn clean_label(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect()
}

fn is_json_content_type(value: &str) -> bool {
    value
        .split(';')
        .next()
        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("application/json"))
}

fn classify_io_error(error: std::io::Error) -> JellyfinError {
    match error.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => err(ErrorKind::Timeout),
        _ => err(ErrorKind::Unreachable),
    }
}

fn classify_ureq_error(error: ureq::Error) -> JellyfinError {
    match error {
        ureq::Error::Timeout(_) => err(ErrorKind::Timeout),
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) | ureq::Error::Pem(_) => err(ErrorKind::Tls),
        ureq::Error::Io(error) => classify_io_error(error),
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => err(ErrorKind::Unreachable),
        ureq::Error::StatusCode(status) => status_error(status),
        ureq::Error::TooManyRedirects | ureq::Error::RedirectFailed => err(ErrorKind::Redirect),
        _ => err(ErrorKind::Unreachable),
    }
}

fn status_error(status: u16) -> JellyfinError {
    match status {
        300..=399 => err(ErrorKind::Redirect),
        401 => err(ErrorKind::Unauthorized),
        403 => err(ErrorKind::Forbidden),
        400 => err(ErrorKind::InvalidResponse),
        408 => err(ErrorKind::Timeout),
        429 | 500..=599 => err(ErrorKind::ServerError),
        _ => err(ErrorKind::InvalidResponse),
    }
}

pub(crate) fn encode_component(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    encoded
}

fn valid_id(value: &str, max: usize) -> Option<String> {
    let value = value.trim();
    (!value.is_empty() && value.len() <= max && !value.chars().any(char::is_control))
        .then(|| value.to_owned())
}

fn parse_quick_connect_data(data: QuickConnectDto) -> Result<QuickConnectData> {
    let secret = data.secret.expose();
    let code = data.code.expose();
    if secret.is_empty()
        || secret.len() > MAX_QC_SECRET_LENGTH
        || secret.chars().any(char::is_control)
        || code.len() != 6
        || !code.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(err(ErrorKind::InvalidResponse));
    }
    Ok(QuickConnectData {
        authenticated: data.authenticated,
        secret: data.secret,
        code: data.code,
        device_id: clean_label(&data.device_id),
        device_name: clean_label(&data.device_name),
        app_name: clean_label(&data.app_name),
        app_version: clean_label(&data.app_version),
        date_added: data
            .date_added
            .map(|value| clean_label(&value))
            .filter(|value| !value.is_empty()),
    })
}

fn parse_auth_result(dto: AuthResultDto) -> Result<AuthResult> {
    let Some(user_id) = valid_id(&dto.user.id, MAX_ID_LENGTH) else {
        return Err(err(ErrorKind::InvalidResponse));
    };
    let user_name = clean_label(&dto.user.name);
    if dto.access_token.is_empty()
        || dto.access_token.len() > MAX_TOKEN_LENGTH
        || dto.access_token.expose().chars().any(char::is_control)
    {
        return Err(err(ErrorKind::InvalidResponse));
    }
    let server_id = match dto.server_id {
        Some(server_id) if !server_id.trim().is_empty() => {
            valid_id(&server_id, MAX_ID_LENGTH).ok_or_else(|| err(ErrorKind::InvalidResponse))?
        }
        _ => String::new(),
    };
    Ok(AuthResult {
        user_id,
        user_name,
        access_token: dto.access_token,
        server_id,
    })
}

pub(crate) struct QuickConnectData {
    pub authenticated: bool,
    pub secret: SecretString,
    pub code: SecretString,
    pub device_id: String,
    pub device_name: String,
    pub app_name: String,
    pub app_version: String,
    pub date_added: Option<String>,
}

impl fmt::Debug for QuickConnectData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QuickConnectData")
            .field("authenticated", &self.authenticated)
            .field("secret", &"<redacted>")
            .field("code", &"<redacted>")
            .finish()
    }
}

pub(crate) struct AuthResult {
    pub user_id: String,
    pub user_name: String,
    pub access_token: SecretString,
    pub server_id: String,
}

impl fmt::Debug for AuthResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthResult")
            .field("user_id", &self.user_id)
            .field("user_name", &self.user_name)
            .field("access_token", &"<redacted>")
            .field("server_id", &self.server_id)
            .finish()
    }
}

pub(crate) struct UserProbe {
    pub id: String,
    pub name: String,
    pub server_id: Option<String>,
}

pub(crate) struct ArtworkBytes {
    pub bytes: Vec<u8>,
    pub content_type: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PublicInfoDto {
    #[serde(default)]
    server_name: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    product_name: Option<String>,
    #[serde(default)]
    id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct QuickConnectDto {
    #[serde(default)]
    authenticated: bool,
    #[serde(default)]
    secret: SecretString,
    #[serde(default)]
    code: SecretString,
    #[serde(default)]
    device_id: String,
    #[serde(default)]
    device_name: String,
    #[serde(default)]
    app_name: String,
    #[serde(default)]
    app_version: String,
    #[serde(default)]
    date_added: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AuthResultDto {
    user: UserDto,
    access_token: SecretString,
    #[serde(default)]
    server_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UserDto {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    server_id: Option<String>,
}
