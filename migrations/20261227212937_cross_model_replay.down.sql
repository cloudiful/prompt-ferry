drop trigger trg_cfg_rev_users_update on public.users;
alter table public.users drop column cross_model_replay;

create trigger trg_cfg_rev_users_update
after update of login_name, password_hash, display_name, is_admin, is_active on public.users
for each row
when (
    old.login_name is distinct from new.login_name
    or old.password_hash is distinct from new.password_hash
    or old.display_name is distinct from new.display_name
    or old.is_admin is distinct from new.is_admin
    or old.is_active is distinct from new.is_active
)
execute function public.prompt_ferry_bump_config_revision();
