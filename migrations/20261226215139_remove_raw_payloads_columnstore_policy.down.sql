CALL add_columnstore_policy('public.request_record_raw_payloads', INTERVAL '1 day', if_not_exists => true);
