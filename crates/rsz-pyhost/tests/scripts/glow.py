# SPDX-License-Identifier: MPL-2.0
# The loop of the installation beside the function which stands in for it, on the letters of a real sign.
from scripts import led_util


class rsz_trial(abstractscreenrenderer):
	def _render(self, state):
		names = {"__name__": "slow"}
		with open("scripts/led_util.py", encoding="utf-8") as text:
			exec(text.read(), names)
		slow, quick = names["render_post"], led_util.render_post
		assert slow.__code__ is not quick.__code__, "nothing stands in for the loop"

		font = ImageFont.truetype("./fonts/dos.ttf", 16)
		for width, height in ((128, 16), (160, 40), (255, 127)):
			sign = Image.new("RGB", (width, height))
			ImageDraw.Draw(sign).text((2, 0), "Os 4321 OLSZYNY", font=font, fill=(255, 160, 0))
			for bloom in (True, False):
				begin = time.perf_counter()
				first = slow(sign, bloom)
				middle = time.perf_counter()
				second = quick(sign, bloom)
				end = time.perf_counter()
				assert first.size == second.size and first.mode == second.mode
				assert first.tobytes() == second.tobytes(), "another picture"
				print("%dx%d, bloom %s: %.1f ms, now %.2f ms" % (
					width, height, bloom, (middle - begin) * 1000, (end - middle) * 1000))
		return Image.new("RGB", (4, 4))
