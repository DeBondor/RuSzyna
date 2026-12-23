# SPDX-License-Identifier: MPL-2.0
"""What every screen starts from: the class it inherits and the names it finds without importing them.

Written for RuSzyna, to give the screens of MaSzyna what they use of its `abstractscreenrenderer.py`. A screen runs in a copy of
the names of this file, so all that is imported here is part of what it may count on.
"""
import builtins
import os
import sys
import time
from math import ceil, cos, floor, radians, sin

from PIL import Image, ImageDraw, ImageFont


def _bring_back():
	"""What Pillow has dropped since the first screens were written: measures counted from the point of the text."""

	def getsize(font, text, *args, **kwargs):
		return font.getbbox(text, *args, **kwargs)[2:]

	def textsize(draw, text, font=None, *args, **kwargs):
		return draw.textbbox((0, 0), text, font, *args, **kwargs)[2:]

	fonts = (getattr(ImageFont, name, None) for name in ("FreeTypeFont", "ImageFont", "TransposedFont"))
	for font in filter(None, fonts):
		if hasattr(font, "getbbox") and not hasattr(font, "getsize"):
			font.getsize = getsize
	if not hasattr(ImageDraw.ImageDraw, "textsize"):
		ImageDraw.ImageDraw.textsize = textsize
	if not hasattr(Image, "ANTIALIAS"):
		Image.ANTIALIAS = Image.LANCZOS


_bring_back()
del _bring_back


class abstractscreenrenderer:
	"""A screen overrides `_render`, which gives a picture of Pillow, and sometimes `_getCommands`."""

	def __init__(self, lookup_path):
		self.width = self.height = 0
		self.format = "RGB"

	# --- what the game calls

	def _render(self, state):
		# a loud colour: a screen which forgot to draw
		return Image.new("RGB", (1, 1), (255, 105, 180))

	def _getCommands(self):
		return []

	def getCommands(self):
		return self._getCommands()

	def render(self, state):
		"""The picture as bytes, the bottom row first."""
		picture = self._render(state)
		self.width, self.height = picture.size
		wanted = self.get_format()
		if picture.mode != wanted:
			picture = picture.convert(wanted)
		return picture.transpose(Image.FLIP_TOP_BOTTOM).tobytes("raw", wanted)

	def get_width(self):
		return self.width

	def get_height(self):
		return self.height

	def get_format(self):
		# a screen with an `__init__` of its own seldom calls ours
		return getattr(self, "format", None) or "RGB"

	def manul_set_format(self, name):
		self.format = name

	# --- what the screens call

	def openimage(self, name):
		"""The picture of that name without its extension. The `.dds` are kept upside down."""
		for extension in (".png", ".tga", ".dds"):
			path = name + extension
			if os.path.isfile(path):
				picture = Image.open(path)
				return picture.transpose(Image.FLIP_TOP_BOTTOM) if extension == ".dds" else picture
		raise FileNotFoundError("no picture " + name)

	def _beside(self, draw, text, x, y, font, color, share):
		# `share` of the width of the text lies to the left of x; the middle of its height is at y
		width, height = draw.textsize(text, font)
		draw.text((x - width * share if share else x, y - height / 2), text, font=font, fill=color)

	def print_left(self, draw, text, X, Y, font, color):
		self._beside(draw, text, X, Y, font, color, 0)

	def print_center(self, draw, text, X, Y, font, color):
		self._beside(draw, text, X, Y, font, color, 0.5)

	def print_right(self, draw, text, X, Y, font, color):
		self._beside(draw, text, X, Y, font, color, 1)

	def print_fixed_with(self, draw, text, start_point, character_count, font, color, correction=0):
		"""Letters in cells as wide as an 8, each at the right of its cell, the text at the right of its cells."""
		cell = font.getsize("8")[0]
		step = cell - correction
		x, y = start_point
		x += step * max(character_count - len(text), 0)
		for letter in text:
			draw.text((x + cell - font.getsize(letter)[0], y), letter, font=font, fill=color)
			x += step

	def rotate_and_paste(self, background, foreground, angle, pivot, center_to_pivot, scale_x=1, scale_y=1):
		"""A hand of a gauge: turned about a point of its own, which comes to `pivot`. y goes up in `center_to_pivot`."""
		turned = foreground.rotate(angle, expand=1)
		sine, cosine = sin(radians(angle)), cos(radians(angle))
		along, across = center_to_pivot[:2]
		x = pivot[0] + int((along * cosine - across * sine) * scale_x)
		y = pivot[1] - int((along * sine + across * cosine) * scale_y)
		width, height = turned.size
		left, top = x - ceil(width / 2), y - ceil(height / 2)
		background.paste(turned, (left, top, left + width, top + height), turned)
