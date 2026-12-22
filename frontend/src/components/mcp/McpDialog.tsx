import { Alert } from '@cloudiful/ui/feedback'
import {
  useEffect,
  useId,
  useMemo,
  useState,
  type ComponentProps,
  type ReactNode,
} from 'react'
import { useForm, useStore } from '@tanstack/react-form'
import type { FormValidateOrFn } from '@tanstack/form-core'
import { ChevronRight, Eye, EyeOff, Info, LoaderCircle } from 'lucide-react'
import type {
  McpCatalogResponse,
  McpProviderDescriptor,
  McpServer,
  User,
} from '@/generated/admin-api'
import type { McpForm } from '@/models'
import { McpBearerTokensEditor } from '@/components/mcp/McpBearerTokensEditor'
import { McpCatalogMultiSelect } from '@/components/mcp/McpCatalogMultiSelect'
import { McpEnvironmentEditor } from '@/components/mcp/McpEnvironmentEditor'
import { McpOAuthPanel } from '@/components/mcp/McpOAuthPanel'
import { ProxySettingsFields } from '@/components/shared/ProxySettingsFields'
import { Badge, Button, Input } from '@cloudiful/ui/controls'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { useLocale } from '@/lib/i18n'
import {
  defaultMcpTimeoutMs,
  isValidMcpTimeout,
  MCP_PROTOCOL_VERSION_AUTO,
  MCP_PROTOCOL_VERSIONS,
  MCP_TIMEOUT_MAX_MS,
  MCP_TIMEOUT_MIN_MS,
} from '@/lib/mcp'
import { isProxyUrlValid } from '@/components/shared/ProxySettingsFields'

type McpDialogProps = {
  catalog: McpCatalogResponse
  catalogError: boolean
  catalogLoading: boolean
  header: string
  initialForm: McpForm
  isAdmin: boolean
  onOAuthConnect: (server: McpServer) => void
  onOAuthDisconnect: (server: McpServer) => void
  oauthPending: boolean
  oauthServer: McpServer | null
  onCloseAutoFocus?: ComponentProps<typeof DialogContent>['onCloseAutoFocus']
  onOpenChange: (open: boolean) => void
  onRefreshCatalog: () => void
  onSave: (form: McpForm) => void
  open: boolean
  providers: McpProviderDescriptor[]
  savePending: boolean
  users: User[]
}

export function McpDialog({
  catalog,
  catalogError,
  catalogLoading,
  header,
  initialForm,
  isAdmin,
  onOAuthConnect,
  onOAuthDisconnect,
  oauthPending,
  oauthServer,
  onOpenChange,
  onRefreshCatalog,
  onSave,
  onCloseAutoFocus,
  open,
  providers,
  savePending,
  users,
}: McpDialogProps) {
  const { t } = useLocale()
  const idPrefix = useId()
  const [urlVisible, setUrlVisible] = useState(false)
  const [timeoutTouched, setTimeoutTouched] = useState(
    initialForm.server_id !== '',
  )
  const form = useForm<
    McpForm,
    undefined,
    undefined,
    undefined,
    undefined,
    undefined,
    FormValidateOrFn<McpForm>,
    undefined,
    undefined,
    undefined,
    undefined,
    never
  >({
    defaultValues: initialForm,
    onSubmit: async ({ value }) => {
      onSave(value)
    },
    validators: {
      onSubmit: ({ value }) => {
        if (!isProxyUrlValid(value.proxy_url)) return t('mcpProxyInvalid')
        if (!isValidMcpTimeout(value.timeout_ms)) return t('mcpTimeoutInvalid')
        return undefined
      },
    },
  })
  const values = useStore(form.store, (state) => state.values)
  const submitError = useStore(form.store, (state) =>
    state.submissionAttempts > 0 && typeof state.errorMap.onSubmit === 'string'
      ? state.errorMap.onSubmit
      : undefined,
  )
  const selectedProvider = providers.find(
    (provider) => provider.id === values.provider_kind,
  )
  const hostedPreset = Boolean(
    values.transport === 'http' &&
    selectedProvider?.default_url != null &&
    selectedProvider.auth === 'bearer',
  )
  const hostedOAuthAvailable = Boolean(
    hostedPreset &&
    selectedProvider?.oauth_url != null &&
    values.scope === 'user',
  )
  const oauthAvailable = hostedPreset
    ? hostedOAuthAvailable
    : values.scope === 'user'

  const httpProviderOptions = useMemo(
    () =>
      providers.filter(
        (provider) => provider.id === 'generic' || provider.default_url,
      ),
    [providers],
  )
  const hasCatalogPreview =
    catalog.tools.length > 0 ||
    catalog.resources.length > 0 ||
    catalog.prompts.length > 0
  const toolLabel =
    values.tool_filter_mode === 'whitelist'
      ? t('allowedTools')
      : t('disabledTools')
  const toolPlaceholder =
    values.tool_filter_mode === 'whitelist'
      ? t('allowedToolsPlaceholder')
      : t('disabledToolsPlaceholder')
  const sourceBoundAdmin = isAdmin && values.source_endpoint_id !== null
  const proxyInvalid = !isProxyUrlValid(values.proxy_url)
  const timeoutInvalid = !isValidMcpTimeout(values.timeout_ms)
  const proxyConfigured = values.proxy_url.trim() !== ''
  const proxySavedKept = !proxyConfigured && values.has_saved_proxy_url === true
  const advancedDirty =
    values.lifecycle_policy !== initialForm.lifecycle_policy ||
    values.lifecycle_manual_protocol_version !==
      initialForm.lifecycle_manual_protocol_version ||
    values.proxy_url.trim() !== initialForm.proxy_url.trim() ||
    values.has_saved_proxy_url !== initialForm.has_saved_proxy_url
  useEffect(() => {
    setUrlVisible(false)
  }, [open, initialForm.server_id, values.provider_kind, values.transport])

  useEffect(() => {
    if (
      selectedProvider?.default_url != null &&
      selectedProvider.auth === 'bearer'
    ) {
      const nextAuthMode =
        values.auth_mode === 'oauth' && hostedOAuthAvailable
          ? 'oauth'
          : 'bearer'
      if (values.auth_mode !== nextAuthMode) {
        form.setFieldValue('auth_mode', nextAuthMode)
      }
      const nextUrl =
        nextAuthMode === 'oauth' && selectedProvider.oauth_url != null
          ? selectedProvider.oauth_url
          : selectedProvider.default_url
      if (values.url !== nextUrl) {
        form.setFieldValue('url', nextUrl)
      }
    }
  }, [
    hostedOAuthAvailable,
    selectedProvider?.auth,
    selectedProvider?.default_url,
    selectedProvider?.oauth_url,
    values.auth_mode,
    values.provider_kind,
    values.scope,
    values.url,
  ])

  function setTransport(transport: McpForm['transport']): void {
    setUrlVisible(false)
    form.setFieldValue('transport', transport)
    if (!timeoutTouched) {
      const nextProvider =
        transport === 'builtin_deepseek'
          ? 'deepseek'
          : transport === 'builtin_minimax'
            ? 'minimax'
            : transport === 'http'
              ? values.provider_kind
              : null
      form.setFieldValue('timeout_ms', defaultMcpTimeoutMs(nextProvider))
    }
    if (
      transport !== 'builtin_minimax' &&
      transport !== 'builtin_deepseek' &&
      values.source_endpoint_id
    ) {
      form.setFieldValue('source_endpoint_id', null)
    }
    if (transport === 'builtin_deepseek') {
      form.setFieldValue('provider_kind', 'deepseek')
    } else if (transport === 'builtin_minimax') {
      form.setFieldValue('provider_kind', 'minimax')
    }
  }

  function setProtocolVersion(value: string): void {
    form.setFieldValue(
      'lifecycle_manual_protocol_version',
      value === MCP_PROTOCOL_VERSION_AUTO ? null : value,
    )
  }

  function updateProxy(value: { proxyUrl: string; hasSaved: boolean }): void {
    form.setFieldValue('proxy_url', value.proxyUrl)
    form.setFieldValue('has_saved_proxy_url', value.hasSaved)
  }

  function close(): void {
    if (savePending) return
    onOpenChange(false)
  }

  const ids = {
    aggregate: `${idPrefix}-aggregate`,
    auth: `${idPrefix}-auth`,
    basic: `${idPrefix}-basic`,
    command: `${idPrefix}-command`,
    connection: `${idPrefix}-connection`,
    lifecyclePolicy: `${idPrefix}-lifecycle-policy`,
    name: `${idPrefix}-name`,
    owner: `${idPrefix}-owner`,
    provider: `${idPrefix}-provider`,
    protocolVersion: `${idPrefix}-protocol-version`,
    scope: `${idPrefix}-scope`,
    toolFilter: `${idPrefix}-tool-filter`,
    toolFilterSection: `${idPrefix}-tool-filter-section`,
    timeout: `${idPrefix}-timeout`,
    transport: `${idPrefix}-transport`,
    url: `${idPrefix}-url`,
  }

  if (!isAdmin)
    return (
      oauthServer && (
        <Dialog onOpenChange={onOpenChange} open={open}>
          <DialogContent
            onCloseAutoFocus={onCloseAutoFocus}
            showCloseButton={!oauthPending}
            className="max-h-[92dvh] overflow-y-auto"
          >
            <DialogHeader>
              <DialogTitle>{header}</DialogTitle>
            </DialogHeader>
            <McpOAuthPanel
              onConnect={onOAuthConnect}
              onDisconnect={onOAuthDisconnect}
              pending={oauthPending}
              scopes={oauthServer ? undefined : selectedProvider?.oauth_scopes}
              server={oauthServer}
            />
          </DialogContent>
        </Dialog>
      )
    )
  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent
        className="flex max-h-[min(94dvh,58rem)] min-h-0 flex-col gap-0 overflow-hidden p-0 sm:max-w-[min(calc(100vw_-_2rem),56rem)]"
        onCloseAutoFocus={onCloseAutoFocus}
        onEscapeKeyDown={(event) => {
          if (savePending) event.preventDefault()
        }}
        onInteractOutside={(event) => {
          if (savePending) event.preventDefault()
        }}
        showCloseButton={!savePending}
      >
        <DialogHeader className="shrink-0 border-b bg-background px-4 py-3 pr-10 sm:px-6">
          <DialogTitle className="break-words text-base">{header}</DialogTitle>
        </DialogHeader>
        <form
          className="flex min-h-0 flex-1 flex-col"
          noValidate
          id="mcp-server-form"
          onSubmit={(event) => {
            event.preventDefault()
            event.stopPropagation()
            if (!savePending) void form.handleSubmit()
          }}
        >
          <div className="min-h-0 flex-1 overflow-y-auto px-4 py-4 sm:px-6">
            <fieldset className="grid min-w-0 gap-5" disabled={savePending}>
              <section
                aria-labelledby={ids.basic}
                className="grid min-w-0 gap-3"
              >
                <h3 className="text-sm font-medium" id={ids.basic}>
                  {t('mcpBasicInfo')}
                </h3>
                <div className="grid min-w-0 gap-3 md:grid-cols-2">
                  <Field className="md:col-span-2" label={t('name')}>
                    <form.Field name="name">
                      {(field) => (
                        <Input
                          className="w-full md:text-sm"
                          aria-label={t('name')}
                          autoComplete="off"
                          id={ids.name}
                          onChange={(event) =>
                            field.handleChange(event.currentTarget.value)
                          }
                          placeholder={t('name')}
                          value={field.state.value}
                        />
                      )}
                    </form.Field>
                  </Field>
                  {isAdmin ? (
                    <Field label={t('scope')}>
                      <form.Field name="scope">
                        {(field) => (
                          <Select
                            onValueChange={(scope) => {
                              const next = scope === 'user' ? 'user' : 'admin'
                              field.handleChange(next)
                              form.setFieldValue(
                                'owner_user_id',
                                next === 'user' ? values.owner_user_id : null,
                              )
                            }}
                            value={field.state.value}
                          >
                            <SelectTrigger
                              aria-label={t('scope')}
                              className="w-full"
                              id={ids.scope}
                            >
                              <SelectValue />
                            </SelectTrigger>
                            <SelectContent>
                              <SelectItem value="admin">
                                {t('scopeAdmin')}
                              </SelectItem>
                              <SelectItem value="user">
                                {t('scopeUser')}
                              </SelectItem>
                            </SelectContent>
                          </Select>
                        )}
                      </form.Field>
                    </Field>
                  ) : null}
                  <Field label={t('aggregateNamingMode')}>
                    <form.Field name="aggregate_naming_mode">
                      {(field) => (
                        <Select
                          onValueChange={(value) =>
                            field.handleChange(
                              value === 'qualified_only'
                                ? 'qualified_only'
                                : 'passthrough_preferred',
                            )
                          }
                          value={field.state.value}
                        >
                          <SelectTrigger
                            aria-label={t('aggregateNamingMode')}
                            className="w-full"
                            disabled={sourceBoundAdmin}
                            id={ids.aggregate}
                          >
                            <SelectValue />
                          </SelectTrigger>
                          <SelectContent>
                            <SelectItem value="passthrough_preferred">
                              {t('aggregateNamingModePassthroughPreferred')}
                            </SelectItem>
                            <SelectItem value="qualified_only">
                              {t('aggregateNamingModeQualifiedOnly')}
                            </SelectItem>
                          </SelectContent>
                        </Select>
                      )}
                    </form.Field>
                  </Field>
                  {isAdmin && values.scope === 'user' ? (
                    <Field className="md:col-span-2" label={t('owner')}>
                      <form.Field name="owner_user_id">
                        {(field) => (
                          <Select
                            onValueChange={(value) =>
                              field.handleChange(value ? Number(value) : null)
                            }
                            value={
                              field.state.value == null
                                ? undefined
                                : String(field.state.value)
                            }
                          >
                            <SelectTrigger
                              aria-label={t('ownerUser')}
                              className="w-full"
                              id={ids.owner}
                            >
                              <SelectValue placeholder={t('ownerUser')} />
                            </SelectTrigger>
                            <SelectContent>
                              {users.map((user) => (
                                <SelectItem
                                  key={user.user_id}
                                  value={String(user.user_id)}
                                >
                                  {user.login_name} — {user.display_name}
                                </SelectItem>
                              ))}
                            </SelectContent>
                          </Select>
                        )}
                      </form.Field>
                    </Field>
                  ) : null}
                </div>
              </section>

              <section
                aria-labelledby={ids.connection}
                className="grid min-w-0 gap-3 border-t pt-4"
              >
                <h3 className="text-sm font-medium" id={ids.connection}>
                  {t('mcpConnection')}
                </h3>
                <div className="grid min-w-0 gap-3 md:grid-cols-2">
                  <Field
                    className={
                      values.transport === 'http' ? undefined : 'md:col-span-2'
                    }
                    label={t('mcpTransport')}
                  >
                    <form.Field name="transport">
                      {(field) => (
                        <Select
                          onValueChange={(value) =>
                            setTransport(value as McpForm['transport'])
                          }
                          value={field.state.value}
                        >
                          <SelectTrigger
                            aria-label={t('mcpTransport')}
                            className="w-full"
                            id={ids.transport}
                          >
                            <SelectValue />
                          </SelectTrigger>
                          <SelectContent>
                            <SelectItem value="http">HTTP MCP</SelectItem>
                            <SelectItem value="stdio">stdio</SelectItem>
                            {values.source_endpoint_id ? (
                              values.transport === 'builtin_deepseek' ||
                              values.provider_kind === 'deepseek' ? (
                                <SelectItem value="builtin_deepseek">
                                  {t('deepseekManaged')}
                                </SelectItem>
                              ) : (
                                <SelectItem value="builtin_minimax">
                                  {t('minimaxManaged')}
                                </SelectItem>
                              )
                            ) : null}
                          </SelectContent>
                        </Select>
                      )}
                    </form.Field>
                  </Field>
                  {values.transport === 'http' ? (
                    <Field
                      hint={t('providerDefaultUrlHint')}
                      label={t('providerKind')}
                    >
                      <form.Field name="provider_kind">
                        {(field) => (
                          <Select
                            onValueChange={(value) => {
                              setUrlVisible(false)
                              if (value === 'parallel') {
                                form.setFieldValue('http_headers_text', '{}')
                              }
                              if (!timeoutTouched) {
                                form.setFieldValue(
                                  'timeout_ms',
                                  defaultMcpTimeoutMs(value),
                                )
                              }
                              field.handleChange(value)
                            }}
                            value={field.state.value || 'generic'}
                          >
                            <SelectTrigger
                              aria-label={t('providerKind')}
                              className="w-full"
                              id={ids.provider}
                            >
                              <SelectValue />
                            </SelectTrigger>
                            <SelectContent>
                              {httpProviderOptions.map((provider) => (
                                <SelectItem
                                  key={provider.id}
                                  value={provider.id}
                                >
                                  {provider.id === 'generic'
                                    ? t('providerGeneric')
                                    : provider.display_name}
                                </SelectItem>
                              ))}
                            </SelectContent>
                          </Select>
                        )}
                      </form.Field>
                    </Field>
                  ) : null}
                  {values.transport === 'http' && !hostedPreset ? (
                    <Field
                      className="md:col-span-2"
                      label={t('mcpUpstreamUrl')}
                    >
                      <div className="flex min-w-0 items-center gap-1">
                        <form.Field name="url">
                          {(field) => (
                            <Input
                              className="w-full md:text-sm"
                              aria-label={t('mcpUpstreamUrl')}
                              autoComplete="off"
                              id={ids.url}
                              onChange={(event) =>
                                field.handleChange(event.currentTarget.value)
                              }
                              placeholder="http://127.0.0.1:3000/mcp"
                              type={urlVisible ? 'text' : 'password'}
                              value={field.state.value}
                            />
                          )}
                        </form.Field>
                        <Button
                          aria-controls={ids.url}
                          aria-label={
                            urlVisible ? t('mcpHideUrl') : t('mcpShowUrl')
                          }
                          aria-pressed={urlVisible}
                          className="shrink-0 p-0 size-8 min-h-8 min-w-8 [&_svg]:size-4"
                          onClick={() => setUrlVisible((visible) => !visible)}
                          type="button"
                          variant="ghost"
                        >
                          {urlVisible ? (
                            <EyeOff aria-hidden="true" />
                          ) : (
                            <Eye aria-hidden="true" />
                          )}
                        </Button>
                      </div>
                    </Field>
                  ) : values.transport === 'stdio' ? (
                    <Field
                      className="md:col-span-2"
                      hint={t('stdioCommandHint')}
                      label={t('mcpStdioCommand')}
                    >
                      <form.Field name="command_argv_text">
                        {(field) => (
                          <Input
                            className="w-full md:text-sm"
                            aria-label={t('mcpStdioCommand')}
                            autoComplete="off"
                            id={ids.command}
                            onChange={(event) =>
                              field.handleChange(event.currentTarget.value)
                            }
                            placeholder='["uvx", "minimax-coding-plan-mcp", "-y"]'
                            value={field.state.value}
                          />
                        )}
                      </form.Field>
                    </Field>
                  ) : values.transport === 'builtin_minimax' ? (
                    <p className="flex min-w-0 items-start gap-2 text-xs text-muted-foreground md:col-span-2">
                      <Info
                        aria-hidden="true"
                        className="mt-0.5 size-4 shrink-0"
                      />
                      <span>{t('minimaxManagedHint')}</span>
                    </p>
                  ) : values.transport === 'builtin_deepseek' ? (
                    <p className="flex min-w-0 items-start gap-2 text-xs text-muted-foreground md:col-span-2">
                      <Info
                        aria-hidden="true"
                        className="mt-0.5 size-4 shrink-0"
                      />
                      <span>{t('deepseekManagedHint')}</span>
                    </p>
                  ) : null}
                  {values.transport === 'http' ? (
                    <Field className="md:col-span-2" label={t('authMode')}>
                      <form.Field name="auth_mode">
                        {(field) => (
                          <Select
                            onValueChange={(value) =>
                              field.handleChange(value as McpForm['auth_mode'])
                            }
                            value={field.state.value}
                          >
                            <SelectTrigger
                              aria-label={t('authMode')}
                              className="w-full"
                              id={ids.auth}
                            >
                              <SelectValue />
                            </SelectTrigger>
                            <SelectContent>
                              {!hostedPreset ? (
                                <>
                                  <SelectItem value="none">
                                    {t('authModeNone')}
                                  </SelectItem>
                                  <SelectItem value="bearer">
                                    {t('authModeBearer')}
                                  </SelectItem>
                                  <SelectItem value="basic">
                                    {t('authModeBasic')}
                                  </SelectItem>
                                </>
                              ) : (
                                <SelectItem value="bearer">
                                  {t('authModeBearer')}
                                </SelectItem>
                              )}
                              {oauthAvailable ? (
                                <SelectItem value="oauth">
                                  {t('authModeOAuth')}
                                </SelectItem>
                              ) : null}
                            </SelectContent>
                          </Select>
                        )}
                      </form.Field>
                    </Field>
                  ) : null}
                  {values.transport === 'http' &&
                  values.auth_mode === 'oauth' &&
                  oauthServer ? (
                    <div className="md:col-span-2">
                      <McpOAuthPanel
                        onConnect={onOAuthConnect}
                        onDisconnect={onOAuthDisconnect}
                        pending={oauthPending}
                        scopes={selectedProvider?.oauth_scopes}
                        server={oauthServer}
                      />
                    </div>
                  ) : null}
                  {values.transport === 'http' &&
                  values.auth_mode === 'oauth' &&
                  !oauthServer ? (
                    <p className="text-xs text-muted-foreground md:col-span-2">
                      {t('oauthHint')}
                    </p>
                  ) : null}
                  {values.transport === 'http' &&
                  values.auth_mode === 'bearer' ? (
                    <div className="md:col-span-2">
                      <form.Field name="bearer_tokens">
                        {(field) => (
                          <McpBearerTokensEditor
                            disabled={savePending}
                            onChange={field.handleChange}
                            tokens={field.state.value}
                          />
                        )}
                      </form.Field>
                    </div>
                  ) : null}
                  {values.transport === 'http' &&
                  values.auth_mode === 'basic' &&
                  !hostedPreset ? (
                    <div className="grid min-w-0 gap-3 md:col-span-2 md:grid-cols-2">
                      <Field label={t('basicUsernamePlaceholder')}>
                        <form.Field name="basic_username">
                          {(field) => (
                            <Input
                              className="w-full md:text-sm"
                              aria-label={t('basicUsernamePlaceholder')}
                              autoComplete="username"
                              onChange={(event) =>
                                field.handleChange(event.currentTarget.value)
                              }
                              placeholder={t('basicUsernamePlaceholder')}
                              value={field.state.value}
                            />
                          )}
                        </form.Field>
                      </Field>
                      <Field label={t('basicPasswordPlaceholder')}>
                        <form.Field name="basic_password">
                          {(field) => (
                            <Input
                              className="w-full md:text-sm"
                              aria-label={t('basicPasswordPlaceholder')}
                              autoComplete="new-password"
                              onChange={(event) =>
                                field.handleChange(event.currentTarget.value)
                              }
                              placeholder={
                                values.has_basic_password
                                  ? t('savedSecret')
                                  : t('basicPasswordPlaceholder')
                              }
                              type="password"
                              value={field.state.value}
                            />
                          )}
                        </form.Field>
                      </Field>
                    </div>
                  ) : null}
                  <div className="grid min-w-0 gap-1.5 md:col-span-2">
                    <Field label={t('mcpTimeout')} hint={t('mcpTimeoutHint')}>
                      <div className="flex min-w-0 items-center gap-2">
                        <form.Field name="timeout_ms">
                          {(field) => (
                            <Input
                              aria-label={t('mcpTimeout')}
                              className="w-full max-w-48 tabular-nums md:text-sm"
                              id={ids.timeout}
                              inputMode="numeric"
                              max={MCP_TIMEOUT_MAX_MS}
                              min={MCP_TIMEOUT_MIN_MS}
                              onChange={(event) => {
                                setTimeoutTouched(true)
                                const raw = event.currentTarget.value
                                field.handleChange(raw === '' ? 0 : Number(raw))
                              }}
                              step={1}
                              type="number"
                              value={
                                Number.isFinite(field.state.value)
                                  ? field.state.value
                                  : ''
                              }
                            />
                          )}
                        </form.Field>
                        <span className="shrink-0 text-xs text-muted-foreground">
                          {t('mcpTimeoutUnit')}
                        </span>
                      </div>
                    </Field>
                    {timeoutInvalid ? (
                      <Alert density="compact" role="alert" tone="danger">
                        {t('mcpTimeoutInvalid')}
                      </Alert>
                    ) : null}
                  </div>
                </div>
                {values.transport === 'stdio' ? (
                  <form.Field name="environment_variables">
                    {(field) => (
                      <McpEnvironmentEditor
                        disabled={savePending}
                        onChange={field.handleChange}
                        variables={field.state.value}
                      />
                    )}
                  </form.Field>
                ) : null}
              </section>

              <section
                aria-labelledby={ids.toolFilterSection}
                className="grid min-w-0 gap-3 border-t pt-4"
              >
                <h3 className="text-sm font-medium" id={ids.toolFilterSection}>
                  {t('mcpToolFilterSection')}
                </h3>
                <div className="grid min-w-0 gap-3 md:grid-cols-2">
                  <Field className="md:col-span-2" label={t('toolFilterMode')}>
                    <form.Field name="tool_filter_mode">
                      {(field) => (
                        <Select
                          onValueChange={(value) =>
                            field.handleChange(
                              value as McpForm['tool_filter_mode'],
                            )
                          }
                          value={field.state.value}
                        >
                          <SelectTrigger
                            aria-label={t('toolFilterMode')}
                            className="w-full"
                            id={ids.toolFilter}
                          >
                            <SelectValue />
                          </SelectTrigger>
                          <SelectContent>
                            <SelectItem value="blacklist">
                              {t('toolFilterModeBlacklist')}
                            </SelectItem>
                            <SelectItem value="whitelist">
                              {t('toolFilterModeWhitelist')}
                            </SelectItem>
                          </SelectContent>
                        </Select>
                      )}
                    </form.Field>
                  </Field>
                  <Field label={toolLabel}>
                    {values.tool_filter_mode === 'whitelist' ? (
                      <form.Field name="allowed_tools">
                        {(field) => (
                          <McpCatalogMultiSelect
                            disabled={savePending}
                            items={catalog.tools}
                            loading={catalogLoading}
                            onChange={field.handleChange}
                            placeholder={toolPlaceholder}
                            value={field.state.value}
                          />
                        )}
                      </form.Field>
                    ) : (
                      <form.Field name="disabled_tools">
                        {(field) => (
                          <McpCatalogMultiSelect
                            disabled={savePending}
                            items={catalog.tools}
                            loading={catalogLoading}
                            onChange={field.handleChange}
                            placeholder={toolPlaceholder}
                            value={field.state.value}
                          />
                        )}
                      </form.Field>
                    )}
                  </Field>
                  <Field
                    hint={t('disabledResourcesHint')}
                    label={t('disabledResources')}
                  >
                    <form.Field name="disabled_resources">
                      {(field) => (
                        <McpCatalogMultiSelect
                          disabled={savePending}
                          items={catalog.resources}
                          loading={catalogLoading}
                          onChange={field.handleChange}
                          placeholder={t('disabledResourcesPlaceholder')}
                          value={field.state.value}
                        />
                      )}
                    </form.Field>
                  </Field>
                </div>
                {catalogError ? (
                  <Alert
                    className="flex flex-wrap items-center justify-between gap-2"
                    role="alert"
                  >
                    <span>{t('error')}</span>
                    <Button
                      className="text-sm"
                      onClick={onRefreshCatalog}
                      type="button"
                      variant="outline"
                    >
                      {t('retry')}
                    </Button>
                  </Alert>
                ) : null}
                {catalogLoading ? (
                  <div
                    aria-label={t('loadingTools')}
                    className="flex items-center gap-2 text-xs text-muted-foreground"
                    role="status"
                  >
                    <LoaderCircle
                      aria-hidden="true"
                      className="size-4 animate-spin"
                    />
                    {t('loadingTools')}
                  </div>
                ) : null}
                {hasCatalogPreview ? (
                  <AggregatePreview catalog={catalog} />
                ) : null}
              </section>

              <details className="group min-w-0 border-t pt-4">
                <summary className="flex min-w-0 cursor-pointer list-none flex-wrap items-center gap-2 rounded-sm text-sm font-medium focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none [&::-webkit-details-marker]:hidden">
                  <ChevronRight
                    aria-hidden="true"
                    className="size-4 shrink-0 transition-transform group-open:rotate-90"
                  />
                  <span>{t('mcpAdvancedConnection')}</span>
                  {advancedDirty ? (
                    <Badge className="shrink-0 px-1.5 py-0 text-[11px] font-normal">
                      {t('mcpModified')}
                    </Badge>
                  ) : null}
                  {!proxyInvalid && proxyConfigured ? (
                    <Badge className="shrink-0 px-1.5 py-0 text-[11px] font-normal">
                      {t('mcpProxyConfigured')}
                    </Badge>
                  ) : !proxyInvalid && proxySavedKept ? (
                    <Badge className="shrink-0 px-1.5 py-0 text-[11px] font-normal">
                      {t('mcpProxySaved')}
                    </Badge>
                  ) : null}
                  {values.lifecycle_policy !== 'auto' ? (
                    <Badge className="shrink-0 px-1.5 py-0 text-[11px] font-normal">
                      {t('lifecyclePolicyLegacy')}
                    </Badge>
                  ) : null}
                  {values.lifecycle_manual_protocol_version ? (
                    <Badge className="shrink-0 px-1.5 py-0 font-mono text-[11px] font-normal">
                      {values.lifecycle_manual_protocol_version}
                    </Badge>
                  ) : null}
                  {proxyInvalid ? (
                    <Badge
                      className="shrink-0 px-1.5 py-0 text-[11px] font-normal"
                      tone="danger"
                    >
                      {t('mcpProxyInvalid')}
                    </Badge>
                  ) : null}
                </summary>
                <div className="mt-3 grid min-w-0 gap-3">
                  <div className="grid min-w-0 gap-3 md:grid-cols-2">
                    <Field
                      hint={t('lifecyclePolicyHint')}
                      label={t('lifecyclePolicy')}
                    >
                      <form.Field name="lifecycle_policy">
                        {(field) => (
                          <Select
                            onValueChange={(value) =>
                              field.handleChange(
                                value as McpForm['lifecycle_policy'],
                              )
                            }
                            value={field.state.value}
                          >
                            <SelectTrigger
                              aria-label={t('lifecyclePolicy')}
                              className="w-full"
                              id={ids.lifecyclePolicy}
                            >
                              <SelectValue />
                            </SelectTrigger>
                            <SelectContent>
                              <SelectItem value="auto">
                                {t('lifecyclePolicyAuto')}
                              </SelectItem>
                              <SelectItem value="legacy_initialize">
                                {t('lifecyclePolicyLegacy')}
                              </SelectItem>
                            </SelectContent>
                          </Select>
                        )}
                      </form.Field>
                    </Field>
                    <Field
                      hint={t('lifecycleManualProtocolVersionHint')}
                      label={t('lifecycleManualProtocolVersion')}
                    >
                      <form.Field name="lifecycle_manual_protocol_version">
                        {(field) => (
                          <Select
                            onValueChange={setProtocolVersion}
                            value={
                              field.state.value ?? MCP_PROTOCOL_VERSION_AUTO
                            }
                          >
                            <SelectTrigger
                              aria-label={t('lifecycleManualProtocolVersion')}
                              className="w-full font-mono"
                              id={ids.protocolVersion}
                            >
                              <SelectValue />
                            </SelectTrigger>
                            <SelectContent>
                              <SelectItem value={MCP_PROTOCOL_VERSION_AUTO}>
                                {t('lifecycleManualProtocolVersionAuto')}
                              </SelectItem>
                              {MCP_PROTOCOL_VERSIONS.map((version) => (
                                <SelectItem key={version} value={version}>
                                  {version}
                                </SelectItem>
                              ))}
                            </SelectContent>
                          </Select>
                        )}
                      </form.Field>
                    </Field>
                  </div>
                  {values.transport === 'http' ? (
                    <div className="grid min-w-0 gap-2">
                      <div className="flex min-w-0 flex-wrap items-center gap-2 text-xs font-medium">
                        <span>{t('proxyUrl')}</span>
                        <InfoHint text={t('mcpProxyUrlHint')} />
                      </div>
                      <ProxySettingsFields
                        hasSaved={values.has_saved_proxy_url}
                        onChange={updateProxy}
                        proxyUrl={values.proxy_url}
                      />
                      {proxyInvalid ? (
                        <Alert density="compact" role="alert" tone="danger">
                          {t('mcpProxyInvalid')}
                        </Alert>
                      ) : null}
                    </div>
                  ) : null}
                </div>
              </details>
            </fieldset>
          </div>
          <DialogFooter className="flex shrink-0 flex-col gap-2 border-t bg-background px-4 py-3 sm:flex-row sm:items-center sm:justify-end sm:px-6">
            {submitError ? (
              <Alert
                className="w-full sm:mr-auto sm:w-auto"
                density="compact"
                role="alert"
                tone="danger"
              >
                {submitError}
              </Alert>
            ) : null}
            <div className="flex shrink-0 justify-end gap-2">
              <Button
                className="text-sm"
                disabled={savePending}
                onClick={close}
                type="button"
                variant="outline"
              >
                {t('cancel')}
              </Button>
              <Button
                className="text-sm [&_svg]:size-4"
                disabled={savePending || proxyInvalid || timeoutInvalid}
                type="submit"
              >
                {savePending ? (
                  <LoaderCircle aria-hidden="true" className="animate-spin" />
                ) : null}
                {t('save')}
              </Button>
            </div>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

type FieldProps = {
  children: ReactNode
  className?: string
  hint?: string
  label: string
}

function Field({ children, className, hint, label }: FieldProps) {
  return (
    <div
      className={['grid min-w-0 gap-1.5', className ?? '']
        .filter(Boolean)
        .join(' ')}
    >
      <div className="flex min-w-0 items-center gap-1 text-xs font-medium">
        <span>{label}</span>
        {hint ? <InfoHint text={hint} /> : null}
      </div>
      {children}
    </div>
  )
}

function InfoHint({ text }: { text: string }) {
  return (
    <span aria-label={text} className="inline-flex shrink-0" title={text}>
      <Info aria-hidden="true" className="size-3.5 text-muted-foreground" />
    </span>
  )
}

function AggregatePreview({ catalog }: { catalog: McpCatalogResponse }) {
  const { t } = useLocale()
  const [query, setQuery] = useState('')
  const categories = useMemo(
    () => [
      { items: catalog.tools, key: 'tools', label: t('tools') },
      { items: catalog.resources, key: 'resources', label: t('resources') },
      { items: catalog.prompts, key: 'prompts', label: t('prompts') },
    ],
    [catalog.prompts, catalog.resources, catalog.tools, t],
  )
  const total = categories.reduce(
    (count, category) => count + category.items.length,
    0,
  )
  const normalizedQuery = query.trim().toLocaleLowerCase()
  const visibleCategories = categories
    .map((category) => ({
      ...category,
      items:
        normalizedQuery === ''
          ? category.items
          : category.items.filter((item) =>
              `${item.name} ${item.aggregate_names.join(' ')}`
                .toLocaleLowerCase()
                .includes(normalizedQuery),
            ),
    }))
    .filter((category) => category.items.length > 0)

  return (
    <details className="group min-w-0 border-t pt-3">
      <summary className="flex min-w-0 cursor-pointer list-none flex-wrap items-center gap-2 rounded-sm text-sm font-medium focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none [&::-webkit-details-marker]:hidden">
        <ChevronRight
          aria-hidden="true"
          className="size-4 shrink-0 transition-transform group-open:rotate-90"
        />
        <span>{t('aggregatePreview')}</span>
        <span className="text-xs font-normal text-muted-foreground">
          {t('mcpAggregatePreviewCount', { count: total })}
        </span>
      </summary>
      <div className="mt-2 grid min-w-0 gap-2">
        <Input
          aria-label={`${t('filter')} ${t('aggregatePreview')}`}
          autoComplete="off"
          className="w-full md:text-sm"
          onChange={(event) => setQuery(event.currentTarget.value)}
          placeholder={t('filter')}
          value={query}
        />
        <div className="max-h-64 min-w-0 overflow-y-auto rounded-md border p-2">
          {visibleCategories.length === 0 ? (
            <p className="py-2 text-xs text-muted-foreground">{t('noData')}</p>
          ) : (
            <div className="grid min-w-0 gap-3">
              {visibleCategories.map((category) => (
                <section className="grid min-w-0 gap-1" key={category.key}>
                  <h4 className="text-xs font-medium">
                    {category.label} ({category.items.length})
                  </h4>
                  <ul className="grid min-w-0 gap-1">
                    {category.items.map((item) => (
                      <li
                        className="grid min-w-0 gap-0.5 border-b py-1 text-xs last:border-b-0"
                        key={item.name}
                      >
                        <span
                          className="min-w-0 break-words font-mono"
                          title={item.name}
                        >
                          {item.name}
                        </span>
                        {item.aggregate_names.length > 0 ? (
                          <span className="break-words font-mono text-muted-foreground">
                            → {item.aggregate_names.join(', ')}
                          </span>
                        ) : null}
                      </li>
                    ))}
                  </ul>
                </section>
              ))}
            </div>
          )}
        </div>
      </div>
    </details>
  )
}
