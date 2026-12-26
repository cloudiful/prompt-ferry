LOCK TABLE public_accounts IN ACCESS EXCLUSIVE MODE;
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM public_accounts WHERE sharing_scope <> 'public') THEN
        RAISE EXCEPTION 'cannot downgrade with non-public accounts';
    END IF;
END;
$$;
ALTER TABLE public_accounts DROP COLUMN member_user_ids, DROP COLUMN sharing_scope;
