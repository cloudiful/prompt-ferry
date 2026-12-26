WITH gate_sessions AS (
    SELECT CASE WHEN bool_or(l.pid = pg_backend_pid()) AND count(*) = count(a.backend_start)
                THEN min(a.backend_start) END AS oldest
    FROM pg_catalog.pg_locks l
    LEFT JOIN pg_catalog.pg_stat_activity a ON a.pid = l.pid AND a.datid = l.database
    WHERE l.locktype = 'advisory' AND l.granted AND l.mode = 'ShareLock'
      AND l.database = (SELECT oid FROM pg_catalog.pg_database WHERE datname = current_database())
      AND l.objsubid = 1 AND ((l.classid::bigint << 32) | l.objid::bigint) = $1
)
SELECT greatest(pg_postmaster_start_time(),
                (SELECT updated_at FROM public.prompt_ferry_node_gate
                 WHERE id = 1 AND state = 'ready' AND generation > 0),
                gate_sessions.oldest) AS "boundary!"
FROM gate_sessions
