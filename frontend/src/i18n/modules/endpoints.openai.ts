// Issue #589 P2c: cohesive OpenAI Platform locale block — upstream plan,
// ChatGPT OAuth login and organization usage. Extracted from
// `endpoints.ts` to keep that module under the 400-line hard cap. Keys stay
// flat and are merged into the same locale object, so the `MessageKey` union
// and the runtime lookup by key are unchanged.
export const endpointOpenAiMessages = {
  'zh-CN': {
    endpointPlan: '上游计划',
    endpointPlanHint:
      'OpenAI 节点可选官方 API Key（Platform）或 ChatGPT Plus/Pro 订阅；订阅计划需要先完成 ChatGPT 登录。',
    endpointPlanPlatformApiKey: '官方 API Key（Platform）',
    endpointPlanChatgptSubscription: 'ChatGPT Plus/Pro 订阅',
    endpointPlanLoginRequired: '先完成下方 ChatGPT 登录，才能选择订阅计划。',
    endpointOAuth: 'ChatGPT 登录',
    endpointOAuthSaveFirst: '保存上游节点后，可在此完成 ChatGPT 登录。',
    endpointOAuthLoading: '正在读取登录状态',
    endpointOAuthNotLoggedIn: '未登录',
    endpointOAuthLoggedIn: '已登录',
    endpointOAuthExpired: '凭据已过期',
    endpointOAuthInvalidated: '授权已失效，需重新登录',
    endpointOAuthExpiresAt: '凭据到期',
    endpointOAuthRelogin: '重新登录',
    endpointOAuthCollapseLogin: '收起登录',
    endpointOAuthMore: '更多操作',
    endpointOAuthRefresh: '刷新凭据',
    endpointOAuthClear: '清除凭据',
    endpointOAuthMethod: '登录方式',
    endpointOAuthRecommended: '推荐',
    endpointOAuthDeviceLogin: '设备码登录',
    endpointOAuthDeviceStart: '开始登录',
    endpointOAuthDeviceRestart: '重新开始',
    endpointOAuthDeviceHint: '打开验证地址并输入设备码，确认后会自动完成登录。',
    endpointOAuthDeviceWaiting: '等待确认…',
    endpointOAuthOpenVerification: '打开验证地址',
    endpointOAuthBrowserLogin: '浏览器登录',
    endpointOAuthBrowserStart: '获取授权链接',
    endpointOAuthBrowserRestart: '重新获取授权链接',
    endpointOAuthOpenAuthorize: '打开授权链接',
    endpointOAuthAuthorizeUrl: '授权链接',
    endpointOAuthRedirectUrl: '粘贴最终跳转地址',
    endpointOAuthRedirectPlaceholder: 'http://localhost:1455/auth/callback?...',
    endpointOAuthRedirectHint:
      '浏览器完成授权后，复制地址栏中的完整地址粘贴到上方；即使 localhost 无法打开，也可复制该地址。',
    endpointOAuthComplete: '完成登录',
    endpointOAuthCopy: '复制',
    endpointOAuthClearConfirmTitle: '清除 ChatGPT 凭据？',
    endpointOAuthClearConfirmDescription:
      '清除后立即生效：将移除已保存的凭据，并把上游计划切回官方 API Key，需重新登录才能使用订阅计划。',
    endpointOAuthClearConfirm: '立即清除',
    endpointOAuthErrorRequired: '请粘贴最终跳转地址。',
    endpointOAuthErrorInvalidLink:
      '跳转地址无效，请粘贴浏览器地址栏中的完整地址。',
    endpointOAuthErrorAuthorizeLink:
      '这是授权链接，请粘贴登录后跳转到的最终地址。',
    endpointOAuthErrorMissingCode:
      '跳转地址缺少 code，请复制登录完成后的完整地址。',
    endpointOAuthErrorMissingState:
      '跳转地址缺少 state，请复制登录完成后的完整地址。',
    endpointOAuthErrorStateMismatch:
      '跳转地址的 state 不匹配，请重新获取授权链接并登录。',
    endpointOAuthErrorDenied: '授权已取消或拒绝，请重试。',
    endpointOAuthErrorExpired: '授权流程已过期，请重新开始登录。',
    endpointOAuthErrorInvalidGrant: '授权已失效，请重新登录。',
    endpointOAuthErrorRateLimited: '请求过于频繁，请稍后重试。',
    endpointOAuthErrorUpstream: 'ChatGPT 登录服务暂时不可用，请重试。',
    endpointOAuthErrorNotConfigured: '尚未保存 ChatGPT 登录凭据。',
    endpointOAuthErrorGeneric: '操作失败，请重试。',
  },
  'en-US': {
    endpointPlan: 'Upstream plan',
    endpointPlanHint:
      'OpenAI endpoints can use the official Platform API key or a ChatGPT Plus/Pro subscription; the subscription plan requires a completed ChatGPT login.',
    endpointPlanPlatformApiKey: 'Platform API key',
    endpointPlanChatgptSubscription: 'ChatGPT Plus/Pro subscription',
    endpointPlanLoginRequired:
      'Complete the ChatGPT login below before selecting the subscription plan.',
    endpointOAuth: 'ChatGPT login',
    endpointOAuthSaveFirst:
      'Save the endpoint first, then complete the ChatGPT login here.',
    endpointOAuthLoading: 'Loading login status',
    endpointOAuthNotLoggedIn: 'Not logged in',
    endpointOAuthLoggedIn: 'Logged in',
    endpointOAuthExpired: 'Credential expired',
    endpointOAuthInvalidated: 'Authorization invalidated — sign in again',
    endpointOAuthExpiresAt: 'Credential expires',
    endpointOAuthRelogin: 'Sign in again',
    endpointOAuthCollapseLogin: 'Collapse login',
    endpointOAuthMore: 'More actions',
    endpointOAuthRefresh: 'Refresh credential',
    endpointOAuthClear: 'Clear credential',
    endpointOAuthMethod: 'Login method',
    endpointOAuthRecommended: 'Recommended',
    endpointOAuthDeviceLogin: 'Device-code login',
    endpointOAuthDeviceStart: 'Start login',
    endpointOAuthDeviceRestart: 'Start over',
    endpointOAuthDeviceHint:
      'Open the verification page and enter the device code; login completes automatically after confirmation.',
    endpointOAuthDeviceWaiting: 'Waiting for confirmation…',
    endpointOAuthOpenVerification: 'Open verification page',
    endpointOAuthBrowserLogin: 'Browser login',
    endpointOAuthBrowserStart: 'Get authorize link',
    endpointOAuthBrowserRestart: 'Get new authorize link',
    endpointOAuthOpenAuthorize: 'Open authorize link',
    endpointOAuthAuthorizeUrl: 'Authorize link',
    endpointOAuthRedirectUrl: 'Paste final redirect address',
    endpointOAuthRedirectPlaceholder: 'http://localhost:1455/auth/callback?...',
    endpointOAuthRedirectHint:
      'After completing authorization in the browser, copy the full address from the address bar and paste it above; even if localhost cannot open, you can still copy the address.',
    endpointOAuthComplete: 'Complete login',
    endpointOAuthCopy: 'Copy',
    endpointOAuthClearConfirmTitle: 'Clear ChatGPT credential?',
    endpointOAuthClearConfirmDescription:
      'This takes effect immediately: the stored credential is removed and the upstream plan falls back to the Platform API key. Sign in again to use the subscription plan.',
    endpointOAuthClearConfirm: 'Clear now',
    endpointOAuthErrorRequired: 'Paste the final redirect address.',
    endpointOAuthErrorInvalidLink:
      'Invalid redirect address. Paste the full address from the browser address bar.',
    endpointOAuthErrorAuthorizeLink:
      'This is the authorize link. Paste the final address you land on after login.',
    endpointOAuthErrorMissingCode:
      'The redirect address is missing the code. Copy the full address after login completes.',
    endpointOAuthErrorMissingState:
      'The redirect address is missing the state. Copy the full address after login completes.',
    endpointOAuthErrorStateMismatch:
      'The redirect address state does not match. Get a new authorize link and sign in again.',
    endpointOAuthErrorDenied:
      'Authorization was cancelled or denied. Try again.',
    endpointOAuthErrorExpired: 'The login flow expired. Start again.',
    endpointOAuthErrorInvalidGrant:
      'Authorization is no longer valid. Sign in again.',
    endpointOAuthErrorRateLimited: 'Too many requests. Try again later.',
    endpointOAuthErrorUpstream:
      'ChatGPT sign-in is temporarily unavailable. Try again.',
    endpointOAuthErrorNotConfigured: 'No ChatGPT credential is stored.',
    endpointOAuthErrorGeneric: 'Request failed. Try again.',
  },
} as const
