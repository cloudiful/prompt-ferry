import type { RedactionConfigSchema } from '../generated/admin-api'

export function createRedactionDefaults(
  config?: RedactionConfigSchema,
): RedactionConfigSchema {
  return {
    enabled: config?.enabled ?? false,
    rules: {
      secret: config?.rules.secret ?? true,
      email: config?.rules.email ?? true,
      ip: config?.rules.ip ?? true,
      cidr: config?.rules.cidr ?? true,
      domain: false,
      url: false,
      phone: false,
      person: false,
      organization: false,
    },
    custom_strings: config?.custom_strings ?? [],
  }
}
