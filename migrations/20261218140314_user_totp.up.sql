ALTER TABLE users ADD COLUMN auth_version uuid NOT NULL DEFAULT gen_random_uuid(),
    ADD COLUMN totp jsonb;

CREATE FUNCTION rotate_user_auth_version() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.login_name, NEW.password_hash, NEW.is_active, NEW.is_admin)
        IS DISTINCT FROM (OLD.login_name, OLD.password_hash, OLD.is_active, OLD.is_admin)
        OR NEW.totp->'binding' IS DISTINCT FROM OLD.totp->'binding'
        OR NEW.totp->'codes' IS DISTINCT FROM OLD.totp->'codes' THEN
        NEW.auth_version := gen_random_uuid();
        IF NEW.totp->'pending' IS NOT NULL THEN NEW.totp := NULL; END IF;
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER users_rotate_auth BEFORE UPDATE ON users
    FOR EACH ROW EXECUTE FUNCTION rotate_user_auth_version();
