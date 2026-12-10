local key = KEYS[1]
local op, revision, candidate = ARGV[1], ARGV[2], ARGV[3]
local identity, incarnation, version = ARGV[4], ARGV[5], ARGV[6]
local expected_generation, expected_boot = ARGV[7], ARGV[8]
local lease, quarantine = tonumber(ARGV[9]), tonumber(ARGV[10])
local function valid_revision(value)
    return type(value) == 'string' and value:match('^[1-9][0-9]*$') and
        (#value < 19 or (#value == 19 and value <= '9223372036854775807'))
end
local function compare_revision(a, b)
    if #a ~= #b then return #a < #b and -1 or 1 end
    if a == b then return 0 end
    return a < b and -1 or 1
end
local function number(value)
    return type(value) == 'number' and value >= 0 and value < 9007199254740991 and value == math.floor(value)
end
if (op ~= 'admit' and op ~= 'renew' and op ~= 'release' and op ~= 'list') or
    not valid_revision(revision) or candidate == '' or not lease or not quarantine or
    lease <= 0 or quarantine <= lease or
    (op ~= 'list' and (identity == '' or incarnation == '' or version == '')) then
    return redis.error_reply('invalid node registry arguments')
end
local info = redis.call('INFO', 'server')
local boot = info:match('run_id:([^\r\n]+)')
if not boot then return redis.error_reply('node registry server identity unavailable') end
local clock = redis.call('TIME')
local now = tonumber(clock[1]) * 1000 + math.floor(tonumber(clock[2]) / 1000)
local kind = redis.call('TYPE', key).ok
if kind ~= 'none' and kind ~= 'hash' then return redis.error_reply('corrupt node registry type') end
local fields = redis.call('HGETALL', key)
local metadata, members = {}, {}
for i = 1, #fields, 2 do
    local name, value = fields[i], fields[i + 1]
    if name:sub(1, 2) == 'n:' then
        local ok, member = pcall(cjson.decode, value)
        if not ok or type(member) ~= 'table' or type(member.identity) ~= 'string' or
            name ~= 'n:' .. member.identity or type(member.incarnation) ~= 'string' or
            member.incarnation == '' or type(member.version) ~= 'string' or
            not valid_revision(member.revision) or not number(member.started_at) or
            not number(member.last_heartbeat_at) or not number(member.deadline) or
            member.started_at > member.last_heartbeat_at or member.last_heartbeat_at >= member.deadline then
            return redis.error_reply('corrupt node registry member')
        end
        members[name] = member
    elseif name == 'generation' or name == 'boot' or name == 'revision' or name == 'not_before' then
        metadata[name] = value
    else
        return redis.error_reply('corrupt node registry metadata')
    end
end
if kind == 'hash' then
    if not metadata.generation or metadata.generation == '' or not metadata.boot or metadata.boot == '' or
        not valid_revision(metadata.revision) or not number(tonumber(metadata.not_before)) or
        redis.call('PTTL', key) ~= -1 then
        return redis.error_reply('corrupt node registry metadata')
    end
    for _, member in pairs(members) do
        if member.revision ~= metadata.revision then return redis.error_reply('corrupt node registry revision') end
    end
end
if kind == 'hash' and compare_revision(revision, metadata.revision) < 0 then return {'fenced'} end
local reset = kind == 'none' or metadata.boot ~= boot or
    (kind == 'hash' and compare_revision(revision, metadata.revision) > 0)
if reset then
    if op ~= 'admit' then return {'unavailable'} end
    redis.call('DEL', key)
    redis.call('HSET', key, 'generation', candidate, 'boot', boot, 'revision', revision, 'not_before', tostring(now + quarantine))
    return {'warming', tostring(quarantine)}
end
if tonumber(metadata.not_before) > now then return {'warming', tostring(tonumber(metadata.not_before) - now)} end
if (op == 'renew' or op == 'release') and
    (metadata.generation ~= expected_generation or metadata.boot ~= expected_boot) then return {'fenced'} end
local field = 'n:' .. identity
local member = members[field]
if (op == 'renew' or op == 'release') and
    (not member or member.deadline <= now or member.incarnation ~= incarnation or member.revision ~= revision) then
    return {'fenced'}
end
for name, entry in pairs(members) do
    if entry.deadline <= now then
        redis.call('HDEL', key, name)
        members[name] = nil
    end
end
if op == 'list' then
    local result = {'snapshot'}
    for _, entry in pairs(members) do table.insert(result, cjson.encode(entry)) end
    return result
end
if op == 'release' then
    redis.call('HDEL', key, field)
    return {'released'}
end
if op == 'admit' and member and member.deadline > now and member.incarnation ~= incarnation then return {'collision'} end
if op == 'admit' and member and member.deadline <= now and member.incarnation == incarnation then return {'fenced'} end
local started = member and member.deadline > now and member.started_at or now
local entry = {identity=identity, incarnation=incarnation, version=version, revision=revision,
    started_at=started, last_heartbeat_at=now, deadline=now + lease}
redis.call('HSET', key, field, cjson.encode(entry))
return {'granted', metadata.generation, boot, tostring(now), tostring(lease)}
