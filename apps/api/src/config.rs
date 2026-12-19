use std::{env, error::Error, fmt};

use horse_http_api::McpGatewayConfig;
use url::Url;

pub struct AppConfig {
    pub port: u16,
    pub database_url: String,
    pub public_origin: String,
    pub frontend_origin: String,
    pub oidc: OidcSettings,
    pub mcp_gateway: Option<(u16, McpGatewayConfig)>,
}

pub struct OidcSettings {
    pub issuer_url: String,
    pub client_id: String,
    pub client_secret: String,
    pub redirect_url: String,
    pub allowed_audiences: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConfigError {
    Missing(&'static str),
    Invalid(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(name) => write!(formatter, "{name} is required"),
            Self::Invalid(message) => formatter.write_str(message),
        }
    }
}

impl Error for ConfigError {}

impl AppConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| env::var(name))
    }

    fn from_lookup(
        lookup: impl Fn(&str) -> Result<String, env::VarError>,
    ) -> Result<Self, ConfigError> {
        let read = |name: &'static str| match lookup(name) {
            Ok(value) => Ok(Some(value)),
            Err(env::VarError::NotPresent) => Ok(None),
            Err(env::VarError::NotUnicode(_)) => {
                Err(ConfigError::Invalid(format!("{name} must be valid UTF-8")))
            }
        };
        let required = |name: &'static str| {
            read(name)?
                .filter(|value| !value.trim().is_empty())
                .ok_or(ConfigError::Missing(name))
        };

        let port = match read("PORT")?.filter(|value| !value.trim().is_empty()) {
            Some(value) => value
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|port| *port != 0)
                .ok_or_else(|| ConfigError::Invalid("PORT must be a non-zero u16".to_owned()))?,
            None => 8080,
        };
        let database_url = required("DATABASE_URL")?;
        let public_origin = parse_origin("PUBLIC_ORIGIN", &required("PUBLIC_ORIGIN")?)?;
        let frontend_origin = match read("FRONTEND_ORIGIN")? {
            Some(value) if value.trim().is_empty() => {
                return Err(ConfigError::Missing("FRONTEND_ORIGIN"));
            }
            Some(value) => parse_origin("FRONTEND_ORIGIN", &value)?,
            None => public_origin.clone(),
        };
        let oidc = OidcSettings {
            issuer_url: read("OIDC_ISSUER_URL")?.unwrap_or_default(),
            client_id: read("OIDC_CLIENT_ID")?.unwrap_or_default(),
            client_secret: read("OIDC_CLIENT_SECRET")?.unwrap_or_default(),
            redirect_url: read("OIDC_REDIRECT_URL")?.unwrap_or_default(),
            allowed_audiences: read("OIDC_ADDITIONAL_AUDIENCES")?
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .collect(),
        };
        let mcp_gateway = mcp_gateway(&read, &required, port, &public_origin)?;

        Ok(Self {
            port,
            database_url,
            public_origin,
            frontend_origin,
            oidc,
            mcp_gateway,
        })
    }
}

const MCP_JWT_SETTINGS: [&str; 5] = [
    "MCP_JWT_HEADER",
    "MCP_JWT_ISSUER",
    "MCP_JWT_AUDIENCE",
    "MCP_JWT_JWKS_URL",
    "MCP_JWT_USER_ID_CLAIM",
];

fn mcp_gateway(
    read: &impl Fn(&'static str) -> Result<Option<String>, ConfigError>,
    required: &impl Fn(&'static str) -> Result<String, ConfigError>,
    web_port: u16,
    public_origin: &str,
) -> Result<Option<(u16, McpGatewayConfig)>, ConfigError> {
    let Some(port) = read("MCP_GATEWAY_PORT")?.filter(|value| !value.trim().is_empty()) else {
        // ポートが無いのに他のMCP設定だけがあると、設定したつもりのゲートウェイが起動しない。
        for name in MCP_JWT_SETTINGS
            .into_iter()
            .chain(["MCP_GATEWAY_PUBLIC_ORIGIN", "MCP_GATEWAY_HOST"])
        {
            if read(name)?.is_some_and(|value| !value.trim().is_empty()) {
                return Err(ConfigError::Invalid(format!(
                    "{name} requires MCP_GATEWAY_PORT"
                )));
            }
        }
        return Ok(None);
    };
    let port = port
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|port| *port != 0 && *port != web_port)
        .ok_or_else(|| {
            ConfigError::Invalid(
                "MCP_GATEWAY_PORT must be a non-zero u16 different from PORT".to_owned(),
            )
        })?;
    let header = required("MCP_JWT_HEADER")?;
    let issuer = required("MCP_JWT_ISSUER")?;
    let audience = required("MCP_JWT_AUDIENCE")?;
    let jwks_url = required("MCP_JWT_JWKS_URL")?;
    let user_id_claim = required("MCP_JWT_USER_ID_CLAIM")?;
    let origin = read("MCP_GATEWAY_PUBLIC_ORIGIN")?;
    let backend_host = read("MCP_GATEWAY_HOST")?;
    let config = McpGatewayConfig::new(
        origin.as_deref().unwrap_or(public_origin),
        backend_host.as_deref(),
        &header,
        &issuer,
        &audience,
        &jwks_url,
        &user_id_claim,
    )
    .map_err(|error| ConfigError::Invalid(error.to_string()))?;
    Ok(Some((port, config)))
}

fn parse_origin(name: &'static str, value: &str) -> Result<String, ConfigError> {
    let url = Url::parse(value.trim())
        .map_err(|error| ConfigError::Invalid(format!("invalid {name}: {error}")))?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return Err(ConfigError::Invalid(format!(
            "{name} must be an absolute http(s) URL"
        )));
    }
    Ok(value.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{AppConfig, ConfigError};

    fn load(vars: &[(&str, &str)]) -> Result<AppConfig, ConfigError> {
        let vars = vars
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect::<HashMap<_, _>>();
        AppConfig::from_lookup(|name| {
            vars.get(name)
                .cloned()
                .ok_or(std::env::VarError::NotPresent)
        })
    }

    fn base() -> Vec<(&'static str, &'static str)> {
        vec![
            (
                "DATABASE_URL",
                "postgres://horse:horse@127.0.0.1:25432/horse",
            ),
            ("PUBLIC_ORIGIN", "http://localhost:3000"),
        ]
    }

    fn with(extra: &[(&'static str, &'static str)]) -> Vec<(&'static str, &'static str)> {
        base().into_iter().chain(extra.iter().copied()).collect()
    }

    #[test]
    fn minimal_configuration_uses_the_default_port_and_no_mcp_gateway() {
        let config = load(&with(&[("PUBLIC_ORIGIN", "https://horse.example.com")])).unwrap();
        assert_eq!(config.port, 8080);
        assert!(config.mcp_gateway.is_none());
        assert_eq!(config.frontend_origin, "https://horse.example.com");
    }

    #[test]
    fn explicitly_configured_frontend_origin_is_preserved() {
        let config = load(&with(&[("FRONTEND_ORIGIN", " https://web.example.com ")])).unwrap();
        assert_eq!(config.public_origin, "http://localhost:3000");
        assert_eq!(config.frontend_origin, "https://web.example.com");
    }

    #[test]
    fn explicitly_blank_frontend_origin_is_rejected() {
        for value in ["", "   "] {
            assert!(matches!(
                load(&with(&[("FRONTEND_ORIGIN", value)])),
                Err(ConfigError::Missing("FRONTEND_ORIGIN"))
            ));
        }
    }

    #[test]
    fn invalid_ports_are_rejected() {
        for port in ["8080a", "0", "-1", "70000"] {
            assert!(
                matches!(load(&with(&[("PORT", port)])), Err(ConfigError::Invalid(_))),
                "{port}"
            );
        }
    }

    #[test]
    fn missing_database_url_and_origins_are_rejected() {
        assert!(matches!(
            load(&[("PUBLIC_ORIGIN", "http://localhost:3000")]),
            Err(ConfigError::Missing("DATABASE_URL"))
        ));
        assert!(matches!(
            load(&[
                (
                    "DATABASE_URL",
                    "postgres://horse:horse@127.0.0.1:25432/horse"
                ),
                ("FRONTEND_ORIGIN", "http://localhost:3000"),
            ]),
            Err(ConfigError::Missing("PUBLIC_ORIGIN"))
        ));
        assert!(matches!(
            load(&with(&[("PUBLIC_ORIGIN", "not a url")])),
            Err(ConfigError::Invalid(_))
        ));
        assert!(matches!(
            load(&with(&[("FRONTEND_ORIGIN", "ftp://localhost")])),
            Err(ConfigError::Invalid(_))
        ));
    }

    #[test]
    fn partial_mcp_configuration_is_rejected() {
        assert!(matches!(
            load(&with(&[("MCP_GATEWAY_PORT", "9090")])),
            Err(ConfigError::Missing("MCP_JWT_HEADER"))
        ));
        assert!(matches!(
            load(&with(&[("MCP_JWT_HEADER", "x-jwt")])),
            Err(ConfigError::Invalid(_))
        ));
    }

    #[test]
    fn complete_mcp_configuration_is_accepted() {
        let config = load(&with(&[
            ("MCP_GATEWAY_PORT", "9090"),
            ("MCP_GATEWAY_PUBLIC_ORIGIN", "https://mcp.example.com"),
            ("MCP_JWT_HEADER", "x-custom-assertion"),
            ("MCP_JWT_ISSUER", "https://auth.example/realms/horse"),
            ("MCP_JWT_AUDIENCE", "horse-mcp-client"),
            (
                "MCP_JWT_JWKS_URL",
                "https://auth.example/realms/horse/certs",
            ),
            ("MCP_JWT_USER_ID_CLAIM", "zitadel_sub"),
        ]))
        .unwrap();
        assert_eq!(config.mcp_gateway.map(|(port, _)| port), Some(9090));
    }
}
