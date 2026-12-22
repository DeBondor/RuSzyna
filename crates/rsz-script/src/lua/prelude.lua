-- SPDX-License-Identifier: MPL-2.0
-- Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/lua.cpp, scripting/luasandbox.cpp,
-- scripting/luaprogram.cpp

-- Runs once in a new state, before any script: takes away what reaches the computer, puts limits around the functions
-- which run in C where the instruction hook isn't called, and makes the eu07 table. A script can change every global, so
-- nothing here may read one after it returned; and there is no debug library, so a script can't reach the locals.

-- host: the functions of mod.rs. slot.world: the function which reaches the simulation (api.rs), there while a script
-- runs. operations: the names of what it does, in the order of their numbers
local host, slot, operations = ...

local error, type, select, tostring, tonumber = error, type, select, tostring, tonumber
local raw_pcall, raw_collect, raw_log = pcall, collectgarbage, math.log
local floor, substring, raw_gsub = math.floor, string.sub, string.gsub
local charge, stopped, message_of, host_log = host.charge, host.stopped, host.message_of, host.log

for _, name in ipairs({ "dofile", "loadfile", "load", "loadstring", "module", "require", "package", "newproxy", "io", "debug" }) do
	_G[name] = nil
end
string.dump = nil

-- counts work done in C, and ends the script when that was too much
local function charged(instructions)
	local why = charge(instructions)
	if why then
		error(why, 0)
	end
end

-- the results go through a table: the C function of Lua 5.1 puts its `true` one past the stack it has asked for when
-- there are more than 20
local unpack = unpack
local function pack(...)
	return { n = select("#", ...), ... }
end
local function gather(call, ...)
	return pack(call(...))
end
local function given(ok, results)
	if ok then
		return true, unpack(results, 1, results.n)
	end
	return false, results
end
local function protected(...)
	return given(raw_pcall(gather, ...))
end

-- the errors of the host are userdata; a script gets their text, without the place in this file
local function plain(problem)
	if type(problem) == "userdata" then
		problem = message_of(problem) or problem
	end
	if type(problem) == "string" and substring(problem, 1, 5) == "eu07:" then
		problem = raw_gsub(problem, "^eu07:%d+: ", "")
		return (raw_gsub(problem, "^attempt to call local 'call' %((.*)%)$", "attempt to call %1"))
	end
	return problem
end

-- the text of an error for the log. __tostring isn't called
local function describe(problem)
	problem = plain(problem)
	if type(problem) == "string" or type(problem) == "number" then
		return "" .. problem
	end
	return "unknown error"
end

-- protected calls --------------------------------------------------------------------------------------------------

-- once the script is being stopped, what would catch the error raises it again
local function caught(ok, ...)
	local why = stopped()
	if why then
		error(why, 0)
	end
	if ok then
		return true, ...
	end
	return false, plain((...))
end

local function guarded_pcall(...)
	if select("#", ...) == 0 then
		error("bad argument #1 to 'pcall' (value expected)", 2)
	end
	return caught(protected(...))
end
pcall = guarded_pcall

-- made of pcall: the handler is called once the error has left the function. where Lua would call it, in the hook which
-- raises the error of the limit, no hook is called, and a handler which loops would never end
local function handled(handler, ok, ...)
	if ok then
		return true, ...
	end
	local _, result = guarded_pcall(handler, (...))
	return false, result
end
function xpcall(...)
	if select("#", ...) < 2 then
		error("bad argument #2 to 'xpcall' (value expected)", 2)
	end
	local call, handler = ...
	return handled(handler, guarded_pcall(call, select(3, ...)))
end

-- each coroutine counts the instructions to its own next hook: a new one pays for them ahead
local raw_create, raw_wrap, raw_resume = coroutine.create, coroutine.wrap, coroutine.resume
function coroutine.create(...)
	charged(1000)
	return raw_create(...)
end
function coroutine.wrap(...)
	charged(1000)
	return raw_wrap(...)
end
function coroutine.resume(...)
	return caught(raw_resume(...))
end

-- the libraries ----------------------------------------------------------------------------------------------------

-- the library function `raw` under its name: `before` gives why it is refused, if it is; what it makes is charged for by
-- its size. `calls`: it calls functions of the script, whose errors go on as they are
local function limited(name, raw, before, calls)
	local function finish(ok, first, ...)
		if ok then
			if type(first) == "string" and #first > 4096 then
				charged(#first / 16)
			end
			return first, ...
		end
		first = plain(first)
		if type(first) == "string" then
			if substring(first, 1, 14) == "bad argument #" then
				error(host.rename(first, name), 3)
			elseif not calls then
				error(first, 3)
			end
		end
		error(first, 0)
	end
	return function(...)
		if before then
			local why = before(...)
			if why then
				error(why, 2)
			end
		end
		return finish(protected(raw, ...))
	end
end

for _, name in ipairs({ "format", "upper", "lower", "reverse" }) do
	string[name] = limited(name, string[name])
end
for _, name in ipairs({ "find", "match", "gmatch", "gsub" }) do
	string[name] = limited(name, string[name], function(subject, pattern, _, plainly)
		return host.pattern(name, subject, pattern, plainly)
	end, name == "gsub")
end

local raw_repeat = string.rep
local function expected(index, name, value)
	error("bad argument #" .. index .. " to 'rep' (" .. name .. " expected, got " .. type(value) .. ")", 0)
end
string.rep = limited("rep", function(text, count, separator)
	text = type(text) == "number" and "" .. text or text
	separator = (separator == nil and "") or (type(separator) == "number" and "" .. separator) or separator
	count = type(count) == "string" and tonumber(count) or count
	if type(text) ~= "string" then
		expected(1, "string", text)
	elseif type(count) ~= "number" then
		expected(2, "number", count)
	elseif type(separator) ~= "string" then
		expected(3, "string", separator)
	end
	-- nan as well
	if not (count >= 1) or #text + #separator == 0 then
		return ""
	end
	-- in floating point: no overflow for any count
	if #text * count + #separator * (count - 1) > 1048576 then
		error("string.rep: the result would be over 1048576 bytes", 0)
	end
	if separator == "" then
		return raw_repeat(text, count)
	end
	return raw_repeat(text .. separator, floor(count) - 1) .. text
end)

local function charge_items(items)
	if type(items) == "table" and #items > 64 then
		charged(#items)
	end
end
table.concat = limited("concat", table.concat, charge_items)
table.sort = limited("sort", table.sort, function(items)
	if type(items) == "table" then
		charged(#items * 8)
	end
end, true)
-- putting an item in the middle moves those after it
local raw_insert, raw_remove = table.insert, table.remove
local insert_at = limited("insert", raw_insert, charge_items)
function table.insert(...)
	if select("#", ...) == 2 and type((...)) == "table" then
		return raw_insert(...)
	end
	return insert_at(...)
end
local remove_at = limited("remove", raw_remove, charge_items)
function table.remove(...)
	if select("#", ...) == 1 and type((...)) == "table" then
		return raw_remove(...)
	end
	return remove_at(...)
end

-- a script doesn't get to tune or stop the collector, and pays for a whole collection
function collectgarbage(option)
	if option == "count" then
		return raw_collect("count")
	elseif option == nil or option == "collect" or option == "step" then
		charged(raw_collect("count") * 8)
		raw_collect("collect")
	end
	return 0
end

-- LuaJIT's takes a base
function math.log(value, base)
	if base ~= nil then
		return raw_log(value) / raw_log(base)
	end
	return raw_log(value)
end

-- C's rand() is shared by the whole program; these draw from a generator of the scripts
local function whole(value, index)
	local number = type(value) == "string" and tonumber(value) or value
	if type(number) ~= "number" then
		error("bad argument #" .. index .. " to 'random' (number expected, got " .. type(value) .. ")", 3)
	end
	return floor(number)
end
function math.random(...)
	local count = select("#", ...)
	if count == 0 then
		return host.unit()
	end
	local low, high = 1, whole((...), 1)
	if count > 1 then
		low, high = high, whole(select(2, ...), 2)
	end
	if not (low <= high) then
		error("bad argument #" .. (count > 1 and 2 or 1) .. " to 'random' (interval is empty)", 2)
	end
	return low + floor(host.unit() * (high - low + 1))
end
function math.randomseed(seed)
	host.reseed(tonumber(seed) or 0)
end

-- of os only the clock
local raw_date = os.date
os = {
	time = os.time,
	clock = os.clock,
	difftime = os.difftime,
	date = limited("date", raw_date, function(format)
		return host.bad_date(format)
	end),
}

bit = {}
for name, operation in pairs(host.bit) do
	local function finish(problem, ...)
		if problem then
			error(problem, 3)
		end
		return ...
	end
	bit[name] = function(...)
		return finish(operation(...))
	end
end

function print(...)
	local text = ""
	for index = 1, select("#", ...) do
		local value = tostring((select(index, ...)))
		text = index == 1 and value or text .. " " .. value
	end
	charged(20 + #text / 16)
	host_log(text)
end

-- eu07 -------------------------------------------------------------------------------------------------------------

-- the functions given to event_create, by the number of the handler
local handlers = {}
local number_of = {}
for number, name in ipairs(operations) do
	number_of[name] = number
end

-- what the simulation answers: what is wrong with the arguments, or nil and the results
local function answer(problem, ...)
	if problem then
		error(problem, 3)
	end
	return ...
end

local function operation(name)
	local number = number_of[name]
	return function(...)
		charged(50)
		return answer(slot.world(number, ...))
	end
end

local handler_failed = operation("handler_failed")

-- the events of the scripts which ran at once, inside the call which has just been made. one which fails is logged, and the
-- one which called it goes on
local function run_now(calls)
	for index = 1, #calls do
		local call = calls[index]
		local ok, problem = protected(handlers[call[1]], call[2], call[3])
		if not ok then
			local why = stopped()
			if why then
				error(why, 0)
			end
			handler_failed(call[2], describe(problem))
		end
	end
end

local events = {}
for _, name in ipairs({
	"event_find", "event_exists", "event_getname", "track_find", "track_isoccupied", "track_isoccupied_n", "isolated_find",
	"isolated_isoccupied", "isolated_isoccupied_n", "isolated_getlength", "train_getname", "dynobj_getname",
	"dynobj_getnextisolated", "spawn_trainset", "memcell_find", "random", "writelog", "writeerrorlog",
}) do
	events[name] = operation(name)
end

local create = number_of.event_create
local function created(handler, problem, id, event, calls)
	if problem then
		error(problem, 3)
	end
	handlers[id] = handler
	run_now(calls)
	if event == nil then
		handlers[id] = nil
		return nil
	end
	return event
end
function events.event_create(name, delay, random_delay, handler)
	charged(50)
	return created(handler, slot.world(create, name, delay, random_delay))
end

for _, name in ipairs({ "event_dispatch", "event_dispatch_n" }) do
	local number = number_of[name]
	local function finish(problem, calls)
		if problem then
			error(problem, 3)
		end
		if calls then
			run_now(calls)
		end
	end
	events[name] = function(...)
		charged(50)
		return finish(slot.world(number, ...))
	end
end

for _, name in ipairs({ "memcell_read", "memcell_read_n" }) do
	local number = number_of[name]
	local function finish(problem, text, value1, value2)
		if problem then
			error(problem, 3)
		end
		return { str = text, num1 = value1, num2 = value2 }
	end
	events[name] = function(...)
		charged(50)
		return finish(slot.world(number, ...))
	end
end

-- the table is read here, as its metatable may be the script's
for _, name in ipairs({ "memcell_update", "memcell_update_n", "dynobj_putvalues" }) do
	local number = number_of[name]
	events[name] = function(target, values)
		charged(50)
		if type(values) ~= "table" then
			error("bad argument #2 to '" .. name .. "' (table expected, got " .. type(values) .. ")", 2)
		end
		local text, value1, value2 = values.str, values.num1, values.num2
		return answer(slot.world(number, target, text, value1, value2))
	end
end

eu07 = {
	events = events,
	read_file = operation("read_file"),
	read_data_file = operation("read_data_file"),
	write_file = operation("write_file"),
}

-- for mod.rs -------------------------------------------------------------------------------------------------------

-- both give the text of the error, if there was one
local function run(call, ...)
	local ok, problem = protected(call, ...)
	if not ok then
		return describe(problem)
	end
end

local function call_handler(id, event, activator)
	return run(handlers[id], event, activator)
end

local function switch_off(id)
	handlers[id] = function() end
end

return run, call_handler, switch_off
