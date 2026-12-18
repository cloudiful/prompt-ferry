ALTER TABLE model_endpoint_rules ADD COLUMN capability_overrides JSONB;
drop trigger trg_cfg_rev_model_endpoint_rules_update on public.model_endpoint_rules;
create trigger trg_cfg_rev_model_endpoint_rules_update
after update of scope, owner_user_id, model_pattern, endpoint_id, priority, enabled, routing_strategy, capability_overrides on public.model_endpoint_rules
for each row when (
    old.scope is distinct from new.scope
    or old.owner_user_id is distinct from new.owner_user_id
    or old.model_pattern is distinct from new.model_pattern
    or old.endpoint_id is distinct from new.endpoint_id
    or old.priority is distinct from new.priority
    or old.enabled is distinct from new.enabled
    or old.routing_strategy is distinct from new.routing_strategy
    or old.capability_overrides is distinct from new.capability_overrides
)
execute function public.prompt_ferry_bump_config_revision();
