# SPDX-License-Identifier: MPL-2.0
# Calls the base class of the installation and ours side by side.


class rsz_trial(abstractscreenrenderer):
	def _render(self, state):
		names = {"__name__": "original"}
		with open("python/local/abstractscreenrenderer.py", encoding="utf-8") as text:
			exec(text.read(), names)
		theirs, ours = names["abstractscreenrenderer"](""), abstractscreenrenderer("")
		missing = [name for name in dir(theirs) if not name.startswith("__") and not hasattr(ours, name)]
		assert not missing, "ours has no %s" % missing
		missing = [name for name in names if name not in globals() and not name.startswith("_") and name != "file_on_disk"]
		assert not missing, "a script would miss %s" % missing

		small = ImageFont.truetype("./fonts/arial.ttf", 17)
		big = ImageFont.truetype("./fonts/dejavusansmono.ttf", 40)
		for font in (small, big):
			assert font.getsize("Zażółć 8") == font.getbbox("Zażółć 8")[2:]

		def compare(what, draw_with):
			pictures = []
			for renderer in (theirs, ours):
				picture = Image.new("RGB", (400, 200), (10, 20, 30))
				draw_with(renderer, picture, ImageDraw.Draw(picture))
				pictures.append(picture.tobytes())
			assert pictures[0] == pictures[1], what + " draws something else"
			assert len(set(pictures[0])) > 3, what + " draws nothing"
			self.compared += 1

		self.compared = 0
		for font in (small, big):
			for text in ("8", "Stacja gg", "121.5"):
				for x, y in ((200, 100), (151.5, 60.25)):
					for name in ("print_left", "print_center", "print_right"):
						compare(name, lambda r, p, d: getattr(r, name)(d, text, x, y, font, (255, 200, 90)))
					for count, correction in ((3, 0), (6, 2), (9, 0)):
						compare("print_fixed_with", lambda r, p, d: r.print_fixed_with(
							d, text, (x - 100, y), count, font, (255, 200, 90), correction))
		hand = Image.new("RGBA", (90, 11), (255, 0, 0, 255))
		ImageDraw.Draw(hand).rectangle((0, 0, 20, 5), fill=(0, 255, 0, 128))
		for angle in (0, 1, 33.3, 90, 135, -77, 359):
			for scale in ((), (1.5, 0.75)):
				for arm in ((35, 0), (20, 7), (-13, 4)):
					compare("rotate_and_paste", lambda r, p, d: r.rotate_and_paste(p, hand, angle, (200, 100), arm, *scale))
		print("%d drawings are the same" % self.compared)

		shot = Image.effect_mandelbrot((40, 30), (-2, -1.5, 1, 1.5), 60)
		for mode in ("RGB", "RGBA"):
			results = []
			for renderer in (theirs, ours):
				renderer.manul_set_format(mode)
				renderer._render = lambda state: shot.convert("RGB")
				results.append((bytes(renderer.render({})), renderer.get_width(), renderer.get_height(), renderer.get_format()))
			assert results[0] == results[1], "render gives something else in " + mode

		folder, found = "scripts/", 0
		for place in ("textures/tabor/", "dynamic/pkp/impuls_v1/"):
			for file in sorted(os.listdir(place))[:4000]:
				if found < 12 and file.lower().endswith((".png", ".tga", ".dds")):
					name = place + file[:-4]
					pictures = [renderer.openimage(name) for renderer in (theirs, ours)]
					assert pictures[0].mode == pictures[1].mode and pictures[0].tobytes() == pictures[1].tobytes(), name
					found += 1
		assert found, "no picture to compare"
		print("%d pictures of the installation are read the same" % found)
		return Image.new("RGB", (4, 4))
