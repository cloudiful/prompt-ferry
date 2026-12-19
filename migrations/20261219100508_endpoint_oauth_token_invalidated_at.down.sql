drop trigger if exists trg_cfg_rev_endpoint_oauth_tokens_update on public.endpoint_oauth_tokens;

create trigger trg_cfg_rev_endpoint_oauth_tokens_update
after update of access_token, refresh_token, expires_at on public.endpoint_oauth_tokens
for each row
when (
    old.access_token is distinct from new.access_token
    or old.refresh_token is distinct from new.refresh_token
    or old.expires_at is distinct from new.expires_at
)
execute function public.prompt_ferry_bump_config_revision();

alter table public.endpoint_oauth_tokens
    drop column if exists invalidated_at;
