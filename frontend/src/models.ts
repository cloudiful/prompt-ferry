import type {
  ConversationEndpointOverride,
  EndpointPlan,
  NativeApi,
  RequestRecordDetail,
  RequestRecordListRow,
  RequestRecordState,
  SessionRouteOptionsResponse,
  EndpointProvider,
  EndpointRegion,
  UsageClearScope,
} from './generated/admin-api'

export type NewUserForm = {
  login_name: string
  password: string
  display_name: string
  is_admin: boolean
}

export type EndpointForm = {
  endpoint_id: string
  scope: 'admin' | 'user'
  owner_user_id: number | null
  name: string
  provider: EndpointProvider
  provider_region: EndpointRegion | null
  // Issue #637: free-form service-tier override. null/blank means inherit
  // (no override); a non-empty value is sent trimmed and wins over the
  // provider/caller default.
  service_tier: string | null
  base_url: string
  api_keys: EndpointApiKeyForm[]
  key_lb_enabled: boolean
  protocol_mode: 'auto' | 'manual'
  native_api_override:
    | 'anthropic_messages'
    | 'responses'
    | 'chat'
    | 'embeddings'
    | 'realtime'
    | null
  // Issue #599 R2c: upstream plan axis (`platform_api_key` |
  // `chatgpt_subscription`). Sent on save; `chatgpt_subscription` requires a
  // completed OAuth login (the server rejects it otherwise) and
  // `has_oauth_token` mirrors the stored credential so the selector can gate.
  plan: EndpointPlan
  has_oauth_token: boolean
  enabled: boolean
  mcp_enabled: boolean
  // Issue #368 Phase C: masked outbound proxy default. `proxy_url` holds
  // the user-typed value (empty means untouched); `has_saved_proxy_url`
  // mirrors the response-side `has_proxy_url` indicator.
  proxy_url: string
  has_saved_proxy_url: boolean
  // Issue #392 Phase L: endpoint default schedule. Empty means all-day;
  // `active_windows_touched` tracks omit-when-untouched like targets.
  active_windows: Array<{ start: string; end: string; days?: number[] }>
  active_windows_touched: boolean
  // Issue #589 P2c: optional OpenAI Admin API Key, independent from the
  // inference API keys and only meaningful for the OpenAI provider.
  // `admin_api_key` holds the newly typed value (empty means untouched and is
  // never prefilled from the response); `has_admin_api_key` mirrors the
  // response indicator; `admin_api_key_clear` requests an explicit clear on
  // save. The secret itself is never echoed back to the client.
  admin_api_key: string
  has_admin_api_key: boolean
  admin_api_key_clear: boolean
}

export type EndpointApiKeyForm = {
  key_label: string
  api_key: string
  has_saved_key: boolean
  enabled: boolean
  key_id: string
}

export type ModelRouteTargetForm = {
  endpoint_id: string
  enabled: boolean
  upstream_model: string
  // Issue #368 Phase C: per-target proxy override (masked). Empty means
  // untouched; `has_saved_proxy_url_override` mirrors the response-side
  // `has_proxy_url_override` indicator.
  proxy_url_override: string
  has_saved_proxy_url_override: boolean
  // Issue #378 Phase J: per-target schedule windows. Empty means all-day.
  // `active_windows_touched` tracks omit-when-untouched: false omits the key
  // (keeps the stored value on PATCH), true sends the array (empty = all-day).
  active_windows: Array<{ start: string; end: string; days?: number[] }>
  active_windows_touched: boolean
  // Issue #392 Phase L: developer->system normalize switch, default off.
  // Always sent as true/false (no omit semantics).
  dev_system_normalize: boolean
  // Issue #566: per-target thinking adaptation switch (pre-flight downgrade
  // + reasoning-echo fingerprint retry), default off. Always sent as
  // true/false (no omit semantics).
  thinking_downgrade_enabled: boolean
  // Issue #464: per-target thinking effort override. null/empty means
  // inherit (follow caller); explicit value is one of
  // none/minimal/low/medium/high/xhigh/max and force-replaces the caller
  // value. Always sent as string|null (no omit).
  thinking_effort_override: string | null
  // Issue #637: per-target free-form service-tier override. null/blank
  // means inherit (endpoint value, else caller/provider default).
  // Optional for legacy forms (same precedent as `native_api?`); the
  // mapper normalizes missing values to inherit. Carried invisibly until
  // the P4 control lands; always sent as string|null (no omit).
  service_tier?: string | null
  // Issue #502 Task 5: per-target compact mode. 'passthrough' (default)
  // keeps native passthrough; 'self_summarize' enables ferry-side handoff
  // summarization for non-Responses targets; 'off' rejects compact.
  // Always sent (no omit).
  compact_mode: string
  // Issue #409 Phase 2: per-target port type. Optional for legacy forms
  // (ModelRouteDialog addTarget); missing means Auto (follow caller).
  // Mapper normalizes to Auto and always sends the value.
  native_api?: NativeApi
  // Issue #1032: per-target embedding dimension override. `null` inherits the
  // caller's dimensions; a positive integer forces the dimension count for the
  // target. It is an override, never a cap, and only the embeddings protocol
  // shows the control.
  embedding_dimensions_override: number | null
  // Issue #1032: transient validation flag for the dimension control. A
  // malformed entry (zero, negative, fraction, non-numeric, out of range)
  // blocks save instead of being silently turned into inherit; the committed
  // value above is unchanged until the entry becomes valid.
  embedding_dimensions_invalid?: boolean
  // This target is the route's manual preference for future
  // unbound sessions. At most one target may carry it; always sent as a
  // plain boolean so route/target toggles preserve it.
  prefer_new_sessions: boolean
}

export type StreamDeltaBatchingForm = {
  enabled: boolean
  flush_window_ms: number
  max_buffer_chars: number
  max_buffer_bytes: number
  flush_on_line_break: boolean
  flush_on_sentence_end: boolean
}

export type ModelRouteForm = {
  rule_id: string
  scope: 'admin' | 'user'
  owner_user_id: number | null
  model_pattern: string
  originalCapabilities?: import('@/generated/admin-api').RouteCapabilities
  capabilityChanges?: import('@/generated/admin-api').RouteCapabilities
  enabled: boolean
  targets: ModelRouteTargetForm[]
}

export type McpForm = {
  server_id: string
  source_endpoint_id: string | null
  scope: 'admin' | 'user'
  owner_user_id: number | null
  name: string
  aggregate_naming_mode: 'qualified_only' | 'passthrough_preferred'
  transport: 'http' | 'stdio' | 'builtin_minimax' | 'builtin_deepseek'
  provider_kind: string
  url: string
  command_argv_text: string
  auth_mode: 'none' | 'bearer' | 'basic' | 'oauth'
  bearer_tokens: McpBearerTokenForm[]
  basic_username: string
  basic_password: string
  has_basic_password: boolean
  // Issue #375 Phase F: masked per-row proxy. `proxy_url` holds the
  // user-typed value (empty means untouched); `has_saved_proxy_url`
  // mirrors the response-side `has_proxy_url` indicator.
  proxy_url: string
  has_saved_proxy_url: boolean
  http_headers_text: string
  environment_variables: McpEnvironmentVariableForm[]
  tool_filter_mode: 'blacklist' | 'whitelist'
  allowed_tools: string[]
  disabled_tools: string[]
  disabled_resources: string[]
  enabled: boolean
  timeout_ms: number
  lifecycle_policy: 'auto' | 'legacy_initialize'
  lifecycle_manual_protocol_version: string | null
}

export type McpBearerTokenForm = {
  token: string
  enabled: boolean
}

export type McpEnvironmentVariableForm = {
  name: string
  source: 'worker' | 'value'
  value: string
  has_saved_value: boolean
}

export type RequestRecordClearForm = {
  scope: UsageClearScope
  user_id: number | null
  start_at: string
  end_at: string
  delete_all: boolean
}

export type NavigationSection =
  | 'api-keys'
  | 'available-models'
  | 'users'
  | 'endpoints'
  | 'mcp'
  | 'node'
  | 'redaction'
  | 'request-records'
  | 'settings'

export type RequestRecordFilterModel = {
  global: { value: string | null; matchMode: string }
  user_key: { value: string | null; matchMode: string }
  model_key: { value: string | null; matchMode: string }
  request_state: { value: RequestRecordState | null; matchMode: string }
  redaction_applied: { value: boolean | null; matchMode: string }
  client_key_id: { value: number | null; matchMode: string }
  endpoint_id?: { value: string | null; matchMode: string }
  mcp_server_id?: { value: string | null; matchMode: string }
  mcp_bearer_token_slot?: { value: number | null; matchMode: string }
}

export type Option<T = string> = {
  label: string
  value: T
}

export type RequestRecordRowView = RequestRecordListRow & {
  actor: string
  request_date: string
  upstream_label: string
  is_session_recognized: boolean
  is_first_turn: boolean
  target: string
  model_key: string
  model_display: string
  session_short_id: string
  session_state: 'recognized' | 'unrecognized'
  user_key: string
}

export type RequestRecordDetailView = RequestRecordDetail & {
  actor: string
  client_installation_short?: string | null
  conversation_source_label: string
  request_date: string
  upstream_label: string
  is_session_recognized: boolean
  is_first_turn: boolean
  is_sub_session: boolean
  target: string
  model_key: string
  model_display: string
  request_user_agent?: string | null
  session_short_id: string
  session_state: 'recognized' | 'unrecognized'
  user_key: string
}

export type SessionRouteOptionsView = SessionRouteOptionsResponse & {
  current_upstream_label: string
}

export type ConversationEndpointOverrideView = ConversationEndpointOverride

export type {
  McpServerListItemView,
  McpServerWorkspaceView,
} from './models/mcp'

export type {
  RequestRecordMcpScope,
  UsageDetailWorkspaceView,
  UsageFacetOptionsView,
  UsageWorkspaceView,
} from './models/usage'

export type {
  EndpointListItemView,
  EndpointsWorkspaceView,
  ModelRouteListItemView,
} from './models/endpoints'

export type { UserListItemView, UsersWorkspaceView } from './models/users'

export type { ApiKeyItemView, ApiKeysWorkspaceView } from './models/api-keys'

export type {
  RedactionOptionView,
  RedactionPreviewStatView,
  RedactionRuleOptionView,
  RedactionWorkspaceView,
} from './models/redaction'
