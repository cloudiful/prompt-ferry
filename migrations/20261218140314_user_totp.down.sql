LOCK TABLE users IN ACCESS EXCLUSIVE MODE;
DO $$ BEGIN
    IF EXISTS (SELECT FROM users WHERE totp IS NOT NULL) THEN
        RAISE EXCEPTION 'Cannot remove user security state while MFA data exists';
    END IF;
END $$;
DROP TRIGGER users_rotate_auth ON users;
DROP FUNCTION rotate_user_auth_version();
ALTER TABLE users DROP COLUMN totp, DROP COLUMN auth_version;
