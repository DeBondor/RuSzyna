-- SPDX-License-Identifier: MPL-2.0
-- Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/lua.cpp, scripting/luasandbox.cpp

-- What a script of a scenery has besides the libraries: the table eu07, and of os the clock. Runs once after sandbox.lua.

-- kit: of sandbox.lua. slot.world: the function which reaches the simulation (api.rs), there while a script runs.
-- operations: the names of what it does, in the order of their numbers. functions: those of which the simulation is asked by a request, by
-- their names below eu07; their numbers follow. places: which argument is a function of the script, 0 for none
local kit, slot, operations, functions, places = ...

local error, type, select, match = error, type, select, string.match
local charged, protected, describe, stopped, run = kit.charged, kit.protected, kit.describe, kit.stopped, kit.run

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

local eu07 = {
	events = events,
	random = events.random,
	read_file = operation("read_file"),
	read_data_file = operation("read_data_file"),
	write_file = operation("write_file"),
}

-- a launcher calls the function of the script with itself and the vehicle, if there is one. it has the number of its function
local function launched(handler, goes_once, problem, id, launcher)
	if problem then
		error(problem, 3)
	end
	handlers[id] = goes_once and function(...)
		-- its function isn't needed any more, and there may be one every second
		handlers[id] = nil
		return handler(...)
	end or handler
	return launcher
end

-- the arguments with nil instead of the function at a place
local function without(place, first, ...)
	if place == 1 then
		return nil, ...
	end
	return first, without(place - 1, ...)
end

local function make(name, number, place)
	if name == "launch.stop" then
		return function(...)
			charged(50)
			handlers[answer(slot.world(number, ...))] = nil
		end
	elseif place == 0 then
		return function(...)
			charged(50)
			return answer(slot.world(number, ...))
		end
	end
	return function(...)
		charged(50)
		local handler = select(place, ...)
		if type(handler) ~= "function" then
			error("bad argument #" .. place .. " to '" .. name .. "' (function expected, got " .. type(handler) .. ")", 2)
		end
		return launched(handler, name == "launch.after", slot.world(number, without(place, ...)))
	end
end

for index, path in ipairs(functions) do
	local group, name = match(path, "^(%w+)%.(.+)$")
	local owner = eu07
	if group then
		owner = eu07[group] or {}
		eu07[group] = owner
	end
	owner[name or path] = make(path, #operations + index, places[index])
end
_G.eu07 = eu07

-- the clock is that of the simulation
os = {
	time = operation("time"),
	clock = operation("clock"),
	date = operation("date"),
	difftime = operation("difftime"),
}
-- the same clock, in plain numbers
local date = os.date
eu07.clock = {
	now = os.clock,
	time = function()
		local now = date("*t")
		return now.hour, now.min, now.sec
	end,
	date = function()
		local now = date("*t")
		return now.year, now.month, now.day
	end,
}

local function call_handler(id, event, activator)
	return run(handlers[id], event, activator)
end

local function switch_off(id)
	handlers[id] = function() end
end

return call_handler, switch_off
