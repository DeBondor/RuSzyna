-- SPDX-License-Identifier: MPL-2.0
-- Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/luaprogram.cpp

-- What a script of a screen has besides the libraries: the table eu07, and the methods of its images, fonts and sprites. Runs
-- once after lua/sandbox.lua.

-- kit: of sandbox.lua. host: the function which draws (screen/lua.rs). operations: the names of what it does, in the order of
-- their numbers
local kit, host, operations = ...

local error, type = error, type
local charged, protected, describe, joined = kit.charged, kit.protected, kit.describe, kit.joined

local number_of = {}
for number, name in ipairs(operations) do
	number_of[name] = number
end

-- what the host answers: what is wrong with the arguments, or nil and the results
local function answer(problem, ...)
	if problem then
		error(problem, 3)
	end
	return ...
end

local function operation(name)
	local number = number_of[name]
	return function(...)
		charged(20)
		return answer(host(number, ...))
	end
end

local function methods(kind, names)
	local result = {}
	for _, name in ipairs(names) do
		result[name] = operation(kind .. "." .. name)
	end
	return result
end
local images = methods("image", {
	"width", "height", "fill", "set", "get", "fill_rect", "draw_text", "draw_text_right", "draw_text_centered", "draw_sprite",
	"draw_image", "led_post", "resize", "copy",
})
local fonts = methods("font", { "height", "text_width" })
local sprites = methods("sprite", { "width", "height" })

local write_log = operation("log")
local function log(...)
	return write_log(joined(...))
end
print = log

eu07 = {
	image = operation("image"),
	font = operation("font"),
	sprite = operation("sprite"),
	time = operation("time"),
	command = operation("command"),
	read_file = operation("read_file"),
	log = log,
	-- runs another script and gives what it returns
	include = function(path)
		charged(20)
		local problem, chunk = host(number_of.include, path)
		if problem then
			error(problem, 2)
		end
		return (chunk())
	end,
}

-- for screen/lua.rs: each gives the text of the error, or nil and its result --------------------------------------------

local function call(work, ...)
	local ok, result = protected(work, ...)
	if ok then
		return nil, result
	end
	return describe(result)
end

-- the table the script returned. its metatable may be the script's, so that reading it may fail or never end
local screen
local init

local function start(chunk)
	screen = chunk()
	return type(screen) == "table"
end
local function read()
	local render = screen.render
	init = screen.init
	return type(render) == "function"
end
local function prepare()
	if type(init) == "function" then
		init()
	end
end
local function render(state)
	return screen.render(state)
end

return images, fonts, sprites, function(chunk)
	return call(start, chunk)
end, function()
	return call(read)
end, function()
	return call(prepare)
end, function(state)
	return call(render, state)
end
