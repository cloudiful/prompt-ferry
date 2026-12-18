import type {
  EndpointPlan,
  EndpointTestResponse,
  ProviderEndpoint,
  ModelEndpointRule,
  ModelRouteTestResponse,
  ModelRouteTestTargetResult,
} from '../generated/admin-api'
import type { Option } from '../models'
import {
  createEndpointListItemView,
  type EndpointViewItemLabels,
} from './endpoints/endpoint-item'
import {
  createModelRouteListItemView,
  type ModelRouteViewItemLabels,
} from './endpoints/model-route-item'

export const ENDPOINT_KEY_PREFIX = 'endpoint'
export const MODEL_ROUTE_KEY_PREFIX = 'modelroute'
export const NETWORK_TEST_KEY_PREFIX = 'networktest'
export const MODEL_ROUTE_CACHE_NAMESPACE = 'model-routes-page'
export const ENDPOINTS_REFRESH_KEY = 'endpoints:refresh'

export type EndpointActionKeyDomain = 'endpoint' | 'modelroute'

export function endpointActionKey(endpointId: string | null): string {
  return `${ENDPOINT_KEY_PREFIX}:${endpointId ?? 'create'}`
}

export function modelRouteActionKey(ruleId: string | null): string {
  return `${MODEL_ROUTE_KEY_PREFIX}:${ruleId ?? 'create'}`
}

export function networkTestKey(
  domain: EndpointActionKeyDomain,
  id: string,
): string {
  return `${NETWORK_TEST_KEY_PREFIX}:${domain}:${id}`
}

export type EndpointListItemView = {
  endpoint_id: string
  name: string
  provider: ProviderEndpoint['provider']
  provider_region: ProviderEndpoint['provider_region']
  plan: EndpointPlan
  // The administrator rows answer this from the stored endpoint; the safe
  // catalog rows omit it, so the field is optional and never guessed.
  has_oauth_token?: boolean
  // Only the administrator rows carry the upstream address.
  base_url?: string
  scope: string
  scope_label: string
  native_api: string
  native_api_label: string
  native_api_source: string
  native_api_source_label: string
  enabled: boolean
  // Only the administrator rows carry the MCP exposure flag.
  mcp_enabled?: boolean
  owner_label: string
  // The administrator rows decide the quota surface from the endpoint
  // itself; the safe catalog rows carry the server-side answer instead.
  quota_eligible?: boolean
  testing: boolean
  toggling: boolean
  test_message: string
  test_severity: 'success' | 'error' | null
}

export type ModelRouteTargetItemView = {
  target_id: string
  endpoint_label: string
  enabled: boolean
  endpoint_enabled: boolean
  upstream_model: string | null
  prefer_new_sessions: boolean
}

export type ModelRouteListItemView = {
  original?: import('@/generated/admin-api').RouteCapabilities
  inherited?: import('@/generated/admin-api').RouteCapabilities
  rule_id: string
  model_pattern: string
  scope: string
  scope_label: string
  enabled: boolean
  owner_label: string
  targets: ModelRouteTargetItemView[]
  testing: boolean
  toggling: boolean
  test_message: string
  test_severity: 'success' | 'warning' | 'error' | null
  test_results: ModelRouteTestTargetResult[]
}

// Endpoint picker option: the label/value pair plus the provider token so
// consumers can render a provider mark next to the endpoint name.
export type EndpointOption = Option<string> & {
  provider: ProviderEndpoint['provider']
}

export type EndpointsWorkspaceView = {
  busy: boolean
  endpoint_first: number
  endpoint_rows: number
  endpoint_total: number
  endpoint_items: EndpointListItemView[]
  model_route_first: number
  model_route_rows: number
  model_route_total: number
  model_route_items: ModelRouteListItemView[]
  endpoint_options: EndpointOption[]
}

type EndpointViewLabels = {
  endpointTestIdle: string
  endpointSourceAuto: string
  endpointSourceDetected: string
  endpointSourceManual: string
  modelRouteTestNoneEligible: string
  modelRouteTestPassed: (passed: number, total: number) => string
  nativeApiAnthropicMessages: string
  nativeApiChat: string
  nativeApiResponses: string
  nativeApiRealtime: string
  owner: string
  scopeAdmin: string
  scopeUser: string
}

export function createEndpointsWorkspaceView(options: {
  busy: boolean
  data: {
    endpoints: {
      items: ProviderEndpoint[]
      page: {
        first: number
        rows: number
        total: number
      }
      testResults: Record<string, EndpointTestResponse>
    }
    modelRoutes: {
      items: ModelEndpointRule[]
      page: {
        first: number
        rows: number
        total: number
      }
      testResults: Record<string, ModelRouteTestResponse>
    }
  }
  labels: EndpointViewLabels
  status: {
    endpoint: {
      testingId: string
      togglingId: string
    }
    modelRoute: {
      testingId: string
      togglingId: string
    }
  }
}): EndpointsWorkspaceView {
  const endpointLabels: EndpointViewItemLabels = {
    endpointTestIdle: options.labels.endpointTestIdle,
    endpointSourceAuto: options.labels.endpointSourceAuto,
    endpointSourceDetected: options.labels.endpointSourceDetected,
    endpointSourceManual: options.labels.endpointSourceManual,
    nativeApiAnthropicMessages: options.labels.nativeApiAnthropicMessages,
    nativeApiChat: options.labels.nativeApiChat,
    nativeApiResponses: options.labels.nativeApiResponses,
    nativeApiRealtime: options.labels.nativeApiRealtime,
    ownerLabel: options.labels.owner,
    scopeAdmin: options.labels.scopeAdmin,
    scopeUser: options.labels.scopeUser,
  }
  const modelRouteLabels: ModelRouteViewItemLabels = {
    endpointTestIdle: options.labels.endpointTestIdle,
    modelRouteTestNoneEligible: options.labels.modelRouteTestNoneEligible,
    modelRouteTestPassed: options.labels.modelRouteTestPassed,
    ownerLabel: options.labels.owner,
    scopeAdmin: options.labels.scopeAdmin,
    scopeUser: options.labels.scopeUser,
  }
  return {
    busy: options.busy,
    endpoint_first: options.data.endpoints.page.first,
    endpoint_rows: options.data.endpoints.page.rows,
    endpoint_total: options.data.endpoints.page.total,
    endpoint_items: options.data.endpoints.items.map((endpoint) =>
      createEndpointListItemView(endpoint, {
        ...endpointLabels,
        testResult:
          options.data.endpoints.testResults[endpoint.endpoint_id] ?? null,
        testingEndpointId: options.status.endpoint.testingId,
        togglingEndpointId: options.status.endpoint.togglingId,
      }),
    ),
    model_route_first: options.data.modelRoutes.page.first,
    model_route_rows: options.data.modelRoutes.page.rows,
    model_route_total: options.data.modelRoutes.page.total,
    model_route_items: options.data.modelRoutes.items.map((route) =>
      createModelRouteListItemView(route, {
        ...modelRouteLabels,
        testResult: options.data.modelRoutes.testResults[route.rule_id] ?? null,
        testingModelRouteId: options.status.modelRoute.testingId,
        togglingModelRouteId: options.status.modelRoute.togglingId,
      }),
    ),
    endpoint_options: options.data.endpoints.items.map((endpoint) => ({
      label: endpoint.name,
      value: endpoint.endpoint_id,
      provider: endpoint.provider,
    })),
  }
}
