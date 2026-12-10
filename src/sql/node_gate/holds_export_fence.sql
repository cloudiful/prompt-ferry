SELECT count(*) = 2 AS held
FROM pg_catalog.pg_locks
WHERE locktype = 'advisory'
  AND database = (SELECT oid FROM pg_catalog.pg_database WHERE datname = current_database())
  AND pid = pg_backend_pid()
  AND mode = 'ExclusiveLock'
  AND granted
  AND objsubid = 1
  AND ((classid::bigint << 32) | objid::bigint) IN (8675309066, 8675309067)
