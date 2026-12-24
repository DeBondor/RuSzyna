-- SPDX-License-Identifier: MPL-2.0
-- The display of the driver of a TEK-4: the speed with the limit, the pressures of the brakes, the next stop with its time and how far
-- the limit ahead is. A touch on its upper right corner makes it brighter or darker.
local screen = {}

local WIDTH, HEIGHT = 480, 320
local letters = {
	["0"] = "01110100011001110101110011000101110", ["1"] = "00100011000010000100001000010001110",
	["2"] = "01110100010000100010001000100011111", ["3"] = "11111000100010000010000011000101110",
	["4"] = "00010001100101010010111110001000010", ["5"] = "11111100001111000001000011000101110",
	["6"] = "00110010001000011110100011000101110", ["7"] = "11111000010001000100010000100001000",
	["8"] = "01110100011000101110100011000101110", ["9"] = "01110100011000101111000010001001100",
	A = "01110100011000111111100011000110001", B = "11110100011000111110100011000111110",
	C = "01110100011000010000100001000101110", D = "11100100101000110001100011001011100",
	E = "11111100001000011110100001000011111", F = "11111100001000011110100001000010000",
	G = "01110100011000010111100011000101111", H = "10001100011000111111100011000110001",
	I = "01110001000010000100001000010001110", J = "00111000100001000010000101001001100",
	K = "10001100101010011000101001001010001", L = "10000100001000010000100001000011111",
	M = "10001110111010110101100011000110001", N = "10001100011100110101100111000110001",
	O = "01110100011000110001100011000101110", P = "11110100011000111110100001000010000",
	Q = "01110100011000110001101011001001101", R = "11110100011000111110101001001010001",
	S = "01111100001000001110000010000111110", T = "11111001000010000100001000010000100",
	U = "10001100011000110001100011000101110", V = "10001100011000110001100010101000100",
	W = "10001100011000110101101011010101010", X = "10001100010101000100010101000110001",
	Y = "10001100011000101010001000010000100", Z = "11111000010001000100010001000011111",
	["."] = "00000000000000000000000000110001100", [":"] = "00000011000110000000011000110000000",
	["-"] = "00000000000000011111000000000000000", ["/"] = "00000000010001000100010001000000000",
}

local function text(image, x, y, words, size, color)
	for letter in tostring(words):upper():gmatch(".") do
		local shape = letters[letter]
		for place = 1, shape and 35 or 0 do
			if shape:byte(place) == 49 then
				local column, row = (place - 1) % 5, math.floor((place - 1) / 5)
				image:fill_rect(x + column * size, y + row * size, size, size, color)
			end
		end
		x = x + 6 * size
	end
	return x
end

local bright = true

local function bar(image, x, name, value, most, color)
	local full = math.max(0, math.min(1, value / most)) * 130
	image:fill_rect(x, 150, 26, 130, { 28, 34, 40 })
	image:fill_rect(x, 280 - math.floor(full), 26, math.floor(full), color)
	text(image, x + 34, 154, name, 2, { 130, 150, 165 })
	text(image, x + 34, 254, string.format("%.1f", value), 3, { 230, 235, 238 })
end

function screen.render(state)
	for _, point in ipairs(state.touches or {}) do
		-- the coordinates of a texture: up is more
		if point[1] > 0.75 and point[2] > 0.75 then bright = not bright end
	end
	local image = eu07.image(WIDTH, HEIGHT, bright and { 10, 16, 22 } or { 2, 3, 4 })
	local white = bright and { 235, 240, 244 } or { 110, 114, 118 }
	local speed, limit = state.velocity or 0, state.velocity_desired or -1
	local fast = limit >= 0 and speed > limit + 3
	text(image, 20, 20, string.format("%3d", math.floor(speed + 0.5)), 14, fast and { 240, 70, 50 } or white)
	text(image, 280, 90, "KM/H", 3, { 130, 150, 165 })
	if limit >= 0 then
		text(image, 280, 24, string.format("%d", limit), 6, { 250, 190, 60 })
	end
	text(image, 366, 90, string.format("%02d:%02d:%02d", state.hours or 0, state.minutes or 0, state.seconds or 0), 2, white)
	bar(image, 20, "PG", state.eimp_pn1_bp or 0, 6, { 70, 170, 240 })
	bar(image, 125, "CH", state.eimp_pn1_bc or 0, 6, { 240, 90, 70 })
	local index = math.max(1, state.train_stationindex or 0)
	local name = state["train_station" .. index .. "_name"]
	text(image, 240, 154, "NEXT STOP", 2, { 130, 150, 165 })
	if name then
		text(image, 240, 180, tostring(name):sub(1, 18), 2, white)
		local hour, minute = state["train_station" .. index .. "_ah"] or -1, state["train_station" .. index .. "_am"] or -1
		if hour >= 0 then
			text(image, 240, 210, string.format("%02d:%02d", hour, math.floor(minute)), 4, white)
		end
	else
		text(image, 240, 180, "-", 2, white)
	end
	return image
end

return screen
