SELECT EXISTS (
    SELECT 1
    FROM users
    WHERE user_id = $1
      AND is_admin
      AND is_active
)
