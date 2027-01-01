# SPDX-License-Identifier: MPL-2.0
"""The side of the screens in Python: files which come from the game instead of the disk, and the calls of the renderers.

The process has no right to open anything, so whatever a script opens is asked of the game: `read`, `font`, `random`, `look`,
`names` and `keep` are functions of the process (`host/mod.rs`), as are `log` and `led_post`. What stands here is convenience and not protection:
a script which goes round it finds a system that refuses.
"""
import builtins
import errno
import importlib
import importlib.machinery
import io
import ntpath
import operator
import os
import posixpath
import stat
import sys

FILE, FOLDER = 1, 2
LOCAL = "python/local/"


# --- files


def _is_path(value):
	return isinstance(value, (str, bytes, os.PathLike))


def _path(value):
	path = os.fspath(value)
	return path.decode("utf-8", "surrogateescape") if isinstance(path, bytes) else path


class _Written(io.BytesIO):
	"""A file being written: the game gets it as a whole when it is closed, and decides what becomes of it."""

	def __init__(self, path, content, at_the_end):
		super().__init__(content)
		self.name = path
		if at_the_end:
			self.seek(0, io.SEEK_END)

	def close(self):
		if not self.closed:
			keep(self.name, self.getvalue())
		super().close()


def _open(file, mode="r", buffering=-1, encoding=None, errors=None, newline=None, closefd=True, opener=None):
	if not _is_path(file):
		raise OSError(errno.EACCES, "a screen opens files by their names")
	path = _path(file)
	kinds = set(mode) & set("rwxa")
	if len(kinds) != 1 or set(mode) - set("rwxabt+"):
		raise ValueError("invalid mode: " + repr(mode))
	kind = kinds.pop()
	if kind == "r" and "+" not in mode:
		content = read(path)
		stream = io.BytesIO(content)
		stream.name = path
	else:
		if kind == "x" and look(path)[0]:
			raise FileExistsError(errno.EEXIST, "the file is there already", path)
		content = b""
		if kind == "r" or kind == "a" and look(path)[0]:
			content = read(path)
		stream = _Written(path, content, kind == "a")
	if "b" in mode:
		return stream
	if encoding in (None, "locale"):
		# what the original takes is the code page of the player's Windows
		try:
			content.decode("utf-8")
			encoding = "utf-8"
		except UnicodeDecodeError:
			encoding = "cp1250"
	return io.TextIOWrapper(stream, encoding, errors, newline)


class _Entry:
	"""What `os.scandir` tells of a file."""

	def __init__(self, folder, name):
		self.name = name
		self.path = os.path.join(folder, name)

	def is_dir(self, follow_symlinks=True):
		return look(self.path)[0] == FOLDER

	def is_file(self, follow_symlinks=True):
		return look(self.path)[0] == FILE

	def is_symlink(self):
		return False

	def stat(self, follow_symlinks=True):
		return _stat(self.path)


class _Entries(list):
	def __enter__(self):
		return iter(self)

	def __exit__(self, *_):
		return None

	def close(self):
		return None


def _stat(path, *, dir_fd=None, follow_symlinks=True):
	kind, size = look(_path(path))
	if not kind:
		raise FileNotFoundError(errno.ENOENT, "there is no such file", path)
	mode = stat.S_IFREG | 0o444 if kind == FILE else stat.S_IFDIR | 0o555
	return os.stat_result((mode, 0, 0, 1, 0, 0, size, 0, 0, 0))


def _exists(path):
	return _is_path(path) and look(_path(path))[0] != 0


def _isfile(path):
	return _is_path(path) and look(_path(path))[0] == FILE


def _isdir(path):
	return _is_path(path) and look(_path(path))[0] == FOLDER


def _makedirs(name, mode=0o777, exist_ok=False):
	"""Folders come by themselves with the files in them."""


def _replace(source, target, *, src_dir_fd=None, dst_dir_fd=None):
	"""Scripts write beside a file and then put the new one in its place."""
	keep(_path(target), read(_path(source)))


def _remove(path, *, dir_fd=None):
	keep(_path(path), b"")


def _refuse(*_, **__):
	raise PermissionError(errno.EACCES, "a screen has no right to do that")


def _give_files_of_the_game():
	builtins.open = io.open = _open
	for module in (ntpath, posixpath):
		module.exists = module.lexists = _exists
		module.isfile = _isfile
		module.isdir = _isdir
		module.getsize = lambda path: _stat(path).st_size
		module.getmtime = module.getatime = module.getctime = lambda path: 0.0
	os.stat = os.lstat = _stat
	os.access = lambda path, mode, **_: _exists(path)
	os.listdir = lambda path=".": names(_path(path))
	os.scandir = lambda path=".": _Entries(_Entry(_path(path), name) for name in names(_path(path)))
	os.makedirs = _makedirs
	os.mkdir = lambda path, mode=0o777, *, dir_fd=None: None
	os.replace = os.rename = _replace
	os.remove = os.unlink = _remove
	os.getcwd = lambda: "."
	os.chdir = os.open = os.rmdir = os.system = os.startfile = _refuse
	# where a script looks for a place of the player's; it becomes a folder among the files kept for the scripts
	for name in ("APPDATA", "LOCALAPPDATA", "USERPROFILE", "HOME", "XDG_DATA_HOME", "TEMP", "TMP"):
		os.environ[name] = "player"


# --- random numbers of the system

# at most so many are asked for at once
MOST_RANDOM = 64 << 10
_random = random


def _urandom(size, /):
	size = operator.index(size)
	if size < 0:
		raise ValueError("negative argument not allowed")
	return b"".join(_random(min(MOST_RANDOM, size - done)) for done in range(0, size, MOST_RANDOM))


def _give_random_numbers():
	"""The system refuses them to the process. `secrets` and `uuid` go by these, too."""
	os.urandom = _urandom
	# it has taken the function out of `os` already, if Pillow has loaded it
	importlib.import_module("random")._urandom = _urandom


# --- modules beside the scripts


class _Loader:
	def __init__(self, path):
		self.path = path

	def create_module(self, spec):
		return None

	def exec_module(self, module):
		code = compile(read(self.path), self.path, "exec", dont_inherit=True)
		exec(code, module.__dict__)
		_quicken(module)


class _Finder:
	"""Modules of the game's folder, as `from scripts import led_util`. Asked last: what Python brings with it goes first."""

	@staticmethod
	def find_spec(name, path=None, target=None):
		last = name.rpartition(".")[2]
		for folder in [""] if path is None else path:
			place = folder + last
			if look(place + "/__init__.py")[0] == FILE:
				spec = importlib.machinery.ModuleSpec(name, _Loader(place + "/__init__.py"), is_package=True)
			elif look(place + ".py")[0] == FILE:
				spec = importlib.machinery.ModuleSpec(name, _Loader(place + ".py"))
			elif look(place)[0] == FOLDER:
				spec = importlib.machinery.ModuleSpec(name, None, is_package=True)
			else:
				continue
			if spec.submodule_search_locations is not None:
				spec.submodule_search_locations.append(place + "/")
			return spec
		return None


# --- the slow loop


def _quicken(module):
	"""Puts the loop over every pixel of `render_post` into a function of the process: 50 screens spend nearly all their time in
	it. Authors may have changed theirs, so it is replaced only when both draw the same trial picture.
	"""
	slow = getattr(module, "render_post", None)
	code = getattr(slow, "__code__", None)
	if code is None or code.co_argcount != 2:
		return
	from PIL import Image

	def render_post(img, bloom=True):
		kind = {"RGB": "RGBX", "RGBA": "RGBA"}.get(img.mode)
		if kind is None:
			return slow(img, bloom)
		width, height = img.size
		pixels = led_post(img.tobytes("raw", kind), width, height, 1 if bloom else 0)
		return Image.frombytes("RGB", (width * 2 + 2, height * 2 + 2), pixels, "raw", "RGBX")

	# wider and higher than the glow reaches, dark and full colours beside each other
	size = 15, 14
	trial = Image.new("RGB", size)
	trial.putdata([(n * 37 % 256, 255 * (n % 5 == 0), n * n % 256) for n in range(size[0] * size[1])])
	try:
		same = all(slow(trial, bloom).tobytes() == render_post(trial, bloom).tobytes() for bloom in (True, False))
	except Exception as error:
		log(1, module.__name__ + ".render_post stays as it is: " + _describe(error))
		return
	if same:
		module.render_post = render_post
	else:
		log(0, module.__name__ + ".render_post draws in its own way and stays as it is")


# --- renderers


class _Log(io.TextIOBase):
	"""What a script prints."""

	def __init__(self, fault):
		self.fault = fault
		self.line = ""

	def writable(self):
		return True

	def write(self, text):
		*lines, self.line = (self.line + text).split("\n")
		for line in lines:
			if line:
				log(self.fault, line)
		self.line = self.line[-2000:]
		return len(text)


def _describe(error):
	"""The error and the lines of the scripts it came through, the last one first."""
	text = type(error).__name__
	message = str(error)
	if isinstance(error, SyntaxError):
		message = "%s (%s:%s)" % (error.msg, error.filename, error.lineno)
	if message:
		text += ": " + message
	places = []
	trace = error.__traceback__
	while trace is not None:
		code = trace.tb_frame.f_code
		if not code.co_filename.startswith("<") and not os.path.isabs(code.co_filename):
			places.append("%s:%d in %s" % (code.co_filename, trace.tb_lineno, code.co_name))
		trace = trace.tb_next
	return "; ".join([text[:1000], *places[:-6:-1]])


class _Host:
	def __init__(self, base):
		self.renderers = {}
		# those which have finished a picture
		self.awake = set()
		self.python = set(dir(builtins))
		self.base = {"__name__": "__main__", "__builtins__": builtins}
		exec(compile(base, "<base>", "exec", dont_inherit=True), self.base)
		self.type = self.base["abstractscreenrenderer"]
		# Every screen runs in names of its own, which start as those of the base. A name it doesn't have it finds among those
		# the screens before it have left here, as when all of them ran in one place.
		self.shared = dict(vars(builtins))
		self.type.__module__ = "abstractscreenrenderer"

	def load(self, script):
		folder, _, name = script.rpartition("/")
		folder += "/" if folder else ""
		for path in (folder + name + ".py", LOCAL + name + ".py"):
			if look(path)[0] == FILE:
				break
		else:
			raise FileNotFoundError("there is no script " + script + ".py")
		scope = {**self.base, "__builtins__": self.shared}
		exec(compile(read(path), path, "exec", dont_inherit=True), scope)
		for known, value in scope.items():
			if known not in self.base and known not in self.python:
				self.shared[known] = value
		made = scope.get(name, self.shared.get(name))
		if made is None:
			raise NameError("the script defines no class " + name)
		renderer = made(folder)
		renderer.manul_set_format("RGBA")
		return renderer

	def picture(self, renderer, state):
		"""The size, the pixels in 4 bytes, whether the fourth says nothing, and whether the bottom row goes first."""
		if getattr(type(renderer), "render", None) is not self.type.render:
			pixels = renderer.render(state)
			return renderer.get_width(), renderer.get_height(), bytes(pixels), 0, 1
		image = renderer._render(state)
		renderer.width, renderer.height = width, height = image.size
		if image.mode == "RGB":
			return width, height, image.tobytes("raw", "RGBX"), 1, 0
		if image.mode != "RGBA":
			image = image.convert("RGBA")
		return width, height, image.tobytes("raw", "RGBA"), 0, 0

	def draw(self, number, script, state):
		loading = 1
		try:
			renderer = self.renderers.get(number)
			if renderer is None:
				renderer = self.renderers[number] = self.load(script)
			loading = 0
			try:
				picture = self.picture(renderer, state)
			except AttributeError as error:
				# Many screens keep what the buttons were like at the end of a picture and compare it in the next one, but only while
				# they have voltage. The original asks for the first picture as the scenery begins; a cab somebody comes into later is
				# wide awake. It is shown one without voltage first, as if it were switched on now.
				if number in self.awake or getattr(error, "obj", None) is not renderer:
					raise
				self.picture(renderer, {**state, **{key: False for key in ("battery", "converter") if key in state}})
				picture = self.picture(renderer, state)
			self.awake.add(number)
			return (*picture, [str(command) for command in renderer.getCommands()])
		except BaseException as error:
			return loading, _describe(error)

	def forget(self, number):
		self.renderers.pop(number, None)
		self.awake.discard(number)


def _versions():
	import PIL

	return sys.version.split()[0], PIL.__version__


def _font_of_the_system(name):
	"""Named with its ending or without, as Pillow takes it."""
	try:
		return font(name if ntpath.splitext(name)[1] else name + ".ttf")
	except OSError:
		raise OSError("cannot open resource") from None


def _start(base):
	from PIL import DdsImagePlugin, Image, ImageFont, TgaImagePlugin  # noqa: F401

	# the formats of the game's pictures, so that Pillow doesn't load all it knows in the middle of a screen
	Image.preinit()
	truetype = ImageFont.truetype
	fonts = {}

	def font_of_the_game(font=None, *args, **kwargs):
		if not _is_path(font):
			return truetype(font, *args, **kwargs)
		path = _path(font)
		content = fonts.get(path)
		if content is None:
			if not _isfile(path):
				content = fonts[path] = _font_of_the_system(ntpath.basename(path))
			else:
				content = fonts[path] = read(path)
		return truetype(io.BytesIO(content), *args, **kwargs)

	ImageFont.truetype = font_of_the_game
	sys.meta_path.append(_Finder)
	sys.stdout, sys.stderr = _Log(0), _Log(1)
	_give_files_of_the_game()
	_give_random_numbers()
	return _Host(base)


_host = None


def start(base):
	global _host
	try:
		_host = _start(base)
		return _versions()
	except BaseException as error:
		return (_describe(error),)


def draw(number, script, state):
	return _host.draw(number, script, state)


def forget(number):
	_host.forget(number)
