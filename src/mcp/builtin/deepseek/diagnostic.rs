use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Diagnostic {
    SourceEndpointMissing,
    SourceEndpointUnavailable,
    SourceEndpointNotDeepSeek,
    SourceEndpointDisabled,
    SourceEndpointNotOptedIn,
    ServerDisabled,
    SourceEndpointMismatch,
    SourceEndpointNotOfficial,
    ProxyRejected,
    UnsupportedTool,
    MissingToolName,
    UnsupportedArguments,
    QueryRequired,
    NoEndpointKey,
    Deadline,
    RequestTimedOut,
    TransportFailed { status: Option<u16> },
    UpstreamStatus { status: u16 },
    RateLimited { status: u16 },
    MalformedResponse,
    Superseded,
}

impl Diagnostic {
    pub(super) fn into_error(self) -> anyhow::Error {
        anyhow::anyhow!("{self}")
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SourceEndpointMissing => {
                write!(formatter, "DeepSeek MCP server has no source endpoint")
            }
            Self::SourceEndpointUnavailable => {
                write!(formatter, "DeepSeek MCP source endpoint is unavailable")
            }
            Self::SourceEndpointNotDeepSeek => {
                write!(
                    formatter,
                    "DeepSeek MCP source endpoint is not a DeepSeek endpoint"
                )
            }
            Self::SourceEndpointDisabled => {
                write!(formatter, "DeepSeek MCP source endpoint is disabled")
            }
            Self::SourceEndpointNotOptedIn => {
                write!(
                    formatter,
                    "DeepSeek MCP is not enabled for the source endpoint"
                )
            }
            Self::ServerDisabled => write!(formatter, "DeepSeek MCP server is disabled"),
            Self::SourceEndpointMismatch => {
                write!(
                    formatter,
                    "DeepSeek MCP source endpoint does not match the server"
                )
            }
            Self::SourceEndpointNotOfficial => {
                write!(
                    formatter,
                    "DeepSeek MCP source endpoint is not the official DeepSeek API"
                )
            }
            Self::ProxyRejected => {
                write!(
                    formatter,
                    "DeepSeek MCP endpoint proxy configuration is invalid"
                )
            }
            Self::UnsupportedTool => write!(formatter, "unknown DeepSeek MCP tool"),
            Self::MissingToolName => write!(formatter, "MCP tools/call is missing params.name"),
            Self::UnsupportedArguments => {
                write!(formatter, "web_search accepts only a query argument")
            }
            Self::QueryRequired => {
                write!(
                    formatter,
                    "web_search requires a query from 1 to 10000 characters"
                )
            }
            Self::NoEndpointKey => {
                write!(
                    formatter,
                    "DeepSeek MCP source endpoint has no enabled API key"
                )
            }
            Self::Deadline => write!(formatter, "DeepSeek MCP call deadline exceeded"),
            Self::RequestTimedOut => write!(formatter, "DeepSeek MCP request timed out"),
            Self::TransportFailed {
                status: Some(status),
            } => {
                write!(
                    formatter,
                    "DeepSeek MCP upstream call failed with HTTP {status}"
                )
            }
            Self::TransportFailed { status: None } => {
                write!(formatter, "DeepSeek MCP upstream call failed")
            }
            Self::UpstreamStatus { status } => {
                write!(formatter, "DeepSeek API returned HTTP {status}")
            }
            Self::RateLimited { status } => {
                write!(
                    formatter,
                    "DeepSeek API rate limited the request (HTTP {status})"
                )
            }
            Self::MalformedResponse => {
                write!(
                    formatter,
                    "DeepSeek API returned a response that is not the documented web_search payload"
                )
            }
            Self::Superseded => {
                write!(
                    formatter,
                    "DeepSeek MCP call ended without a successful upstream attempt"
                )
            }
        }
    }
}
