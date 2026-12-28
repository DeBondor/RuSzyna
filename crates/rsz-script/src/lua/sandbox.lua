-- SPDX-License-Identifier: MPL-2.0
-- Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/luasandbox.cpp, scripting/luaprogram.cpp

-- Runs once in a new state, before any script: takes away what reaches the computer, puts limits around the functions
-- which run in C where the instruction hook isn't called, and replaces those which differ between systems. A script can
-- change every global, so nothing here may read one after it returned; and there is no debug library, so a script can't
-- reach the locals.

-- host: the functions of host.rs
local host = ...

local error, type, select = error, type, select
local raw_pcall, raw_collect, raw_tostring, raw_tonumber = pcall, collectgarbage, tostring, tonumber
local floor, substring, raw_gsub, raw_find = math.floor, string.sub, string.gsub, string.find
local charge, stopped, message_of, host_log = host.charge, host.stopped, host.message_of, host.log

for _, name in ipairs({ "dofile", "loadfile", "load", "loadstring", "module", "require", "package", "newproxy", "io", "os", "debug" }) do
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

-- results go through a table: some C functions of Lua 5.1 put a value more than they asked the stack for when there are
-- over 20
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
		return (raw_gsub(problem, "^attempt to call %a+ 'call' %((.*)%)$", "attempt to call %1"))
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

-- coroutines and protected calls -------------------------------------------------------------------------------------

local raw_create, raw_resume, raw_yield = coroutine.create, coroutine.resume, coroutine.yield
local raw_running, raw_status = coroutine.running, coroutine.status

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

-- each coroutine counts the instructions to its own next hook: a new one pays for them ahead
local function create(call)
	charged(1000)
	return raw_create(function(...)
		return pack(call(...))
	end)
end

-- a protected call in a coroutine runs in one of its own, so that the function can yield, as in LuaJIT: Lua 5.1 can't yield
-- through the C of its pcall. the coroutine of a script it belongs to:
local outer = setmetatable({}, { __mode = "k" })
local function own(coroutine)
	while outer[coroutine] do
		coroutine = outer[coroutine]
	end
	return coroutine
end
local function through(inner, ok, results)
	if ok and raw_status(inner) == "suspended" then
		return through(inner, raw_resume(inner, raw_yield(results)))
	end
	return caught(given(ok, results))
end

local function guarded_pcall(...)
	if select("#", ...) == 0 then
		error("bad argument #1 to 'pcall' (value expected)", 2)
	end
	local here = raw_running()
	if not here then
		return caught(protected(...))
	end
	local call = ...
	local inner = create(call)
	outer[inner] = here
	return through(inner, raw_resume(inner, select(2, ...)))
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

local function need(kind, value, index, name)
	if type(value) ~= kind then
		error("bad argument #" .. index .. " to '" .. name .. "' (" .. kind .. " expected, got " .. type(value) .. ")", 3)
	end
end

local function resume(coroutine, ...)
	return caught(given(raw_resume(coroutine, ...)))
end
local function passed(ok, ...)
	if ok then
		return ...
	end
	error((...), 0)
end
coroutine = {
	create = function(call)
		need("function", call, 1, "create")
		return create(call)
	end,
	resume = function(...)
		need("thread", (...), 1, "resume")
		return resume(...)
	end,
	wrap = function(call)
		need("function", call, 1, "wrap")
		local made = create(call)
		return function(...)
			return passed(resume(made, ...))
		end
	end,
	yield = function(...)
		return raw_yield(pack(...))
	end,
	running = function()
		local here = raw_running()
		return here and own(here)
	end,
	status = function(thread)
		need("thread", thread, 1, "status")
		local here = raw_running()
		if here and own(here) == thread then
			return "running"
		end
		return raw_status(thread)
	end,
}

-- what the game gives a script keeps its metatable to itself
local raw_metatable = getmetatable
function getmetatable(...)
	if type((...)) == "userdata" then
		return false
	end
	return raw_metatable(...)
end

-- numbers and texts --------------------------------------------------------------------------------------------------

local number_text, raw_format = host.number_text, string.format
-- the addresses of tables and functions differ from run to run: they are numbered in the order they are first shown
local shown, count = setmetatable({}, { __mode = "k" }), 0
local addressed = { table = true, ["function"] = true, thread = true, userdata = true }
local function text_of(...)
	if select("#", ...) == 0 then
		error("bad argument #1 to 'tostring' (value expected)", 2)
	end
	local value = ...
	local kind = type(value)
	if kind == "number" then
		-- whole numbers are written the same everywhere
		if value == floor(value) and value > -1e14 and value < 1e14 and (value ~= 0 or 1 / value > 0) then
			return raw_tostring(value)
		end
		return number_text(value)
	end
	local text = raw_tostring(value)
	if addressed[kind] and type(text) == "string" and raw_find(text, "^%a+: %w+$") then
		if not shown[value] then
			count = count + 1
			shown[value] = raw_format("%08x", count)
		end
		return kind .. ": 0x" .. shown[value]
	end
	return text
end
tostring = text_of

local read_number = host.read_number
function tonumber(...)
	local count = select("#", ...)
	if count == 0 then
		error("bad argument #1 to 'tonumber' (value expected)", 2)
	end
	local value, base = ...
	if base == nil or base == 10 then
		if type(value) == "number" then
			return value
		end
		return type(value) == "string" and read_number(value) or nil
	end
	if type(value) == "number" then
		value = text_of(value)
	end
	need("string", value, 1, "tonumber")
	base = raw_tonumber(base)
	if not base or base < 2 or base > 36 then
		error("bad argument #2 to 'tonumber' (base out of range)", 2)
	end
	return read_number(value, floor(base))
end

local function numeric(value, index, name, level)
	local number = value
	if type(value) == "string" then
		number = read_number(value)
	end
	if type(number) ~= "number" then
		error("bad argument #" .. index .. " to '" .. name .. "' (number expected, got "
			.. (value == nil and "no value" or type(value)) .. ")", level or 3)
	end
	return number
end

-- the functions of C give other last digits on other systems
for name, compute in pairs(host.math) do
	math[name] = function(value)
		return compute(numeric(value, 1, name))
	end
end
local raw_power, logarithm = host.power, host.math.log
local square_root = math.sqrt
-- a ^ b, see source.rs. the squares and roots most scripts take need no call of the host
local function power(value, exponent)
	if type(value) ~= "number" or type(exponent) ~= "number" then
		local base = type(value) == "string" and read_number(value) or value
		local other = type(exponent) == "string" and read_number(exponent) or exponent
		if type(base) ~= "number" or type(other) ~= "number" then
			local ok, result = raw_pcall(function() return value ^ exponent end)
			if ok then
				-- by a metamethod
				return result
			end
			result = plain(result)
			if type(result) ~= "string" or not raw_find(result, "^attempt to perform arithmetic on") then
				error(result, 0)
			end
			local wrong = type(base) ~= "number" and type(value) or type(exponent)
			error("attempt to perform arithmetic on a " .. wrong .. " value", 2)
		end
		value, exponent = base, other
	end
	if exponent == 2 then
		return value * value
	elseif exponent == 0.5 and value >= 0 then
		return square_root(value)
	end
	return raw_power(value, exponent)
end
function math.pow(value, exponent)
	return power(numeric(value, 1, "pow"), numeric(exponent, 2, "pow"))
end
function math.atan2(y, x)
	return host.atan2(numeric(y, 1, "atan2"), numeric(x, 2, "atan2"))
end
-- LuaJIT's takes a base
function math.log(value, base)
	if base ~= nil then
		return logarithm(numeric(value, 1, "log")) / logarithm(numeric(base, 2, "log"))
	end
	return logarithm(numeric(value, 1, "log"))
end

-- C's rand() is shared by the whole program; these draw from a generator of the scripts
function math.random(...)
	local count = select("#", ...)
	if count == 0 then
		return host.unit()
	end
	local low, high = 1, floor(numeric((...), 1, "random"))
	if count > 1 then
		low, high = high, floor(numeric(select(2, ...), 2, "random"))
	end
	if not (low <= high) then
		error("bad argument #" .. (count > 1 and 2 or 1) .. " to 'random' (interval is empty)", 2)
	end
	return low + floor(host.unit() * (high - low + 1))
end
function math.randomseed(seed)
	host.reseed(numeric(seed, 1, "randomseed"))
end

-- the libraries ------------------------------------------------------------------------------------------------------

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

for _, name in ipairs({ "upper", "lower", "reverse" }) do
	string[name] = limited(name, string[name])
end
local function pattern_check(name)
	return function(subject, pattern, _, plainly)
		return host.pattern(name, subject, pattern, plainly)
	end
end
for _, name in ipairs({ "find", "match", "gsub" }) do
	string[name] = limited(name, string[name], pattern_check(name), name == "gsub")
end
-- the search of gmatch goes on in C whenever the script calls the iterator, so each call looks at the limits as well. one
-- which has come to the end isn't called again: it would go through the rest of the subject every time, to find nothing
do
	local call = string.gmatch
	string.gmatch = limited("gmatch", function(...)
		local iterate, over = call(...), false
		local function found(first, ...)
			over = first == nil
			return first, ...
		end
		return limited("gmatch", function()
			if not over then
				return found(iterate())
			end
		end, function()
			charged(10)
		end)
	end, pattern_check("gmatch"))
end

-- made by the host, as C's differ in what they round and how they write exponents. what isn't a text is written by tostring,
-- as in LuaJIT
local host_format = host.format
function string.format(...)
	local problem, result, as_text = host_format(...)
	if as_text then
		local arguments = pack(...)
		repeat
			arguments[as_text] = text_of(arguments[as_text])
			problem, result, as_text = host_format(unpack(arguments, 1, arguments.n))
		until not as_text
	end
	if problem then
		error(problem, 2)
	end
	charged(20 + #result / 16)
	return result
end

local raw_repeat = string.rep
local function expected(index, name, value)
	error("bad argument #" .. index .. " to 'rep' (" .. name .. " expected, got " .. type(value) .. ")", 0)
end
string.rep = limited("rep", function(text, count, separator)
	text = type(text) == "number" and text_of(text) or text
	separator = (separator == nil and "") or (type(separator) == "number" and text_of(separator)) or separator
	count = type(count) == "string" and read_number(count) or count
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

local function joined(...)
	local text = ""
	for index = 1, select("#", ...) do
		local value = text_of((select(index, ...)))
		text = index == 1 and value or text .. " " .. value
	end
	charged(20 + #text / 16)
	return text
end
function print(...)
	host_log(joined(...))
end

-- both give the text of the error, if there was one
local function run(call, ...)
	local ok, problem = protected(call, ...)
	if not ok then
		return describe(problem)
	end
end

-- for the rest of the prelude, and for Rust
return {
	charged = charged,
	protected = protected,
	describe = describe,
	stopped = stopped,
	run = run,
	power = power,
	joined = joined,
}
